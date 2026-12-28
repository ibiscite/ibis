using Microsoft.UI.Xaml;

namespace IbisPicker;

public sealed partial class PickerWindow
{
    private sealed record RecentPreview(WinPreviewTarget Target, string Title, string? LibraryFile);
    private readonly List<RecentPreview> recentPreviews = [];
    private readonly HashSet<PreviewWindow> previewWindows = [];
    private readonly Dictionary<(WinPreviewTarget Target, string? Library), PreviewWindow> previewRequests = [];
    private readonly Dictionary<string, PreviewWindow> previewDocuments = [];
    private PreviewWindow? pickerPreview;
    private WinPreviewShortcut[] previewKeys = [];

    private async Task LoadPreviewKeys()
    {
        try
        {
            using var connection = new PreviewConnection();
            previewKeys = (await new PreviewEngine(connection.Turn).Keys(closing.Token)).Shortcuts;
            settingsWindow?.ShowPreviewKeys(previewKeys);
        }
        catch (Exception error) when (IsEngineError(error)) { }
    }

    internal void OpenPreviewArgument(PickerLaunch request)
    {
        var target = request.Kind == LaunchKind.Evidence
            ? WinPreviewTarget.Evidence(request.Target) : WinPreviewTarget.Argument(request.Target);
        void Open() => OpenPreviewWindow(target, request.Page, request.Find, request.LibraryFile);
        if (savedSettings is not null || !EnsureEngine())
        {
            Open();
            return;
        }
        Enqueue(async client =>
        {
            try
            {
                if (savedSettings is null)
                    await ReadSetupSettings(client);
            }
            finally { Open(); }
        });
    }

    private void OpenPreviewFor(ItemRef item, string? printed = null, bool asksPage = false,
        PreviewWireAnchor? handoff = null, ulong? peek = null, string? words = null) =>
        OpenPreviewWindow(WinPreviewTarget.Reference(item), printed, libraryFile: openedLibrary?.File,
            fromPicker: AppWindow.IsVisible, asksPage: asksPage, handoff: handoff, peek: peek, words: words);

    private void OpenPreviewWindow(WinPreviewTarget target, string? printed = null, string? find = null,
        string? libraryFile = null, bool fromPicker = false, bool asksPage = false,
        PreviewWireAnchor? handoff = null, ulong? peek = null, string? words = null)
    {
        if (closing.IsCancellationRequested)
            return;
        try
        {
            var request = (target, libraryFile);
            // Quote claims use Reader's own subscribed channel on the shared daemon.
            // They must never borrow the draft's channel or enter the recent PDF list.
            bool reusable = target.Quote is null;
            bool usesPicker = reusable && (fromPicker || AppWindow.IsVisible && previewRequests.TryGetValue(request, out var current) &&
                ReferenceEquals(current, pickerPreview));
            var origin = usesPicker && EnsureEngine() ? engine : null;
            Func<Func<PickerEngine, Task>, Task>? turn = origin is null ? null : work => PreviewTurn(origin, work);
            Action? refresh = origin is null ? null : () => RefreshPreviewCitation(origin);
            var reader = new PreviewWindow(target, printed, find, libraryFile, turn, refresh,
                reusable ? doc => RememberPreview(target, doc.Title, libraryFile) : null, origin,
                (candidate, doc) =>
                {
                    if (string.IsNullOrEmpty(doc.Identity))
                        return true;
                    var documentKey = doc.Identity;
                    if (previewDocuments.TryGetValue(documentKey, out var matching) &&
                        !ReferenceEquals(candidate, matching))
                    {
                        if (reusable) previewRequests[request] = matching;
                        var activePicker = AppWindow.IsVisible && ReferenceEquals(matching, pickerPreview) ? engine : null;
                        FocusPreview(matching, matching.Reopen(candidate, doc, activePicker));
                        candidate.Close();
                        return false;
                    }
                    foreach (var identity in previewDocuments.Where(entry => ReferenceEquals(entry.Value, candidate))
                        .Select(entry => entry.Key).ToArray())
                        previewDocuments.Remove(identity);
                    previewDocuments[documentKey] = candidate;
                    if (reusable && doc.Reference is { } item)
                        previewRequests.TryAdd((WinPreviewTarget.Reference(item), libraryFile), candidate);
                    return true;
                }, handoff, peek, asksPage, words);
            previewWindows.Add(reader);
            if (reusable) previewRequests[request] = reader;
            reader.Closed += (_, _) =>
            {
                previewWindows.Remove(reader);
                foreach (var requestKey in previewRequests.Where(entry => ReferenceEquals(entry.Value, reader))
                    .Select(entry => entry.Key).ToArray())
                    previewRequests.Remove(requestKey);
                foreach (var identity in previewDocuments.Where(entry => ReferenceEquals(entry.Value, reader))
                    .Select(entry => entry.Key).ToArray())
                    previewDocuments.Remove(identity);
                if (!ReferenceEquals(pickerPreview, reader))
                    return;
                pickerPreview = null;
                if (!closing.IsCancellationRequested && AppWindow.IsVisible)
                {
                    Activate();
                    if (peekSide is null || peekShowButton?.Focus(FocusState.Programmatic) != true)
                        Search.Focus(FocusState.Programmatic);
                }
            };
            ApplyAppearance(reader);
            FocusPreview(reader, origin);
        }
        catch (Exception error) when (IsEngineError(error))
        {
            ReportRequestFailure();
        }
    }

    private void FocusPreview(PreviewWindow reader, PickerEngine? origin)
    {
        if (origin is not null)
            pickerPreview = reader;
        if (reader.AppWindow.Presenter is Microsoft.UI.Windowing.OverlappedPresenter
            { State: Microsoft.UI.Windowing.OverlappedPresenterState.Minimized } presenter)
            presenter.Restore();
        BringForward(reader, fromShortcut: true);
    }

    private async Task PreviewTurn(PickerEngine origin, Func<PickerEngine, Task> work)
    {
        if (closing.IsCancellationRequested || !ReferenceEquals(engine, origin))
            throw new OperationCanceledException();
        var done = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        Enqueue(async connected =>
        {
            try
            {
                if (done.Task.IsCompleted || !ReferenceEquals(origin, connected))
                    throw new OperationCanceledException();
                await work(connected);
                done.TrySetResult();
            }
            catch (Exception error) { done.TrySetException(error); }
        });
        try { await done.Task.WaitAsync(TimeSpan.FromSeconds(60), closing.Token); }
        catch (TimeoutException error)
        {
            done.TrySetCanceled();
            throw new IOException(SettingsDeclaration.Text("timedOut"), error);
        }
    }

    private void RefreshPreviewCitation(PickerEngine origin)
    {
        long source = libraryRevision, input = inputRevision;
        Enqueue(async connected =>
        {
            if (!ReferenceEquals(connected, origin) || !AppWindow.IsVisible)
                return;
            ApplyReply(await connected.PickerFormatAsync(new(), closing.Token), source, input);
            if (AppWindow.IsVisible)
            {
                Activate();
                Search.Focus(FocusState.Programmatic);
            }
        });
    }

    private void ChoosePreviewFile()
    {
        try
        {
            if (LibraryFilePicker.Pick(this, ["pdf"], null, button: SettingsDeclaration.Text("preview-open")) is { } file)
                OpenPreviewWindow(WinPreviewTarget.Argument(file));
        }
        catch (Exception error) when (IsShellError(error))
        {
            ReportRequestFailure();
        }
    }

    private void RememberPreview(WinPreviewTarget target, string title, string? libraryFile)
    {
        recentPreviews.RemoveAll(entry => entry.Target == target);
        recentPreviews.Insert(0, new RecentPreview(target, title, libraryFile));
        if (recentPreviews.Count > 8)
            recentPreviews.RemoveAt(8);
        if (notificationArea is { } tray)
            tray.Previews = recentPreviews.Select(entry =>
                new NotificationArea.RecentPreview(entry.Target, entry.Title, entry.LibraryFile)).ToArray();
    }
}
