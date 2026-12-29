using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Input;
using Windows.ApplicationModel.DataTransfer;

namespace IbisPicker;

// What only the window or Windows can do. The engine asks, this does it once, in order, and says what became of it.
public sealed partial class PickerWindow
{
    private readonly Queue<(PickerEngine Client, PickerTaskNews News)> tasks = new();
    private bool carrying;

    // The activation pipe and the paste worker can check a delivery without touching the window. Each cancellation
    // starts a new turn, and a delivery holds only in the turn of the press that asked for it.
    private long deliveryTurn;
    private PickerTasks replies = new();
    private PickerDragSource? dragSource;
    private bool draggingOut;

    internal void CancelDelivery() => Interlocked.Increment(ref deliveryTurn);

    private PickerGuard? CaptureGuard() =>
        PickerGuard.Capture(Interlocked.Read(ref deliveryTurn), ScreenSnip.GetClipboardSequenceNumber());

    private bool Matches(PickerGuard guard) =>
        guard.Matches(Interlocked.Read(ref deliveryTurn), ScreenSnip.GetClipboardSequenceNumber());

    // The picker's own hand-over to the document also deactivates it.
    private void Deactivated(bool ownWindow)
    {
        if (!ownWindow && !handingOff)
            CancelDelivery();
    }

    private async void Carry(PickerEngine client, PickerTaskNews news)
    {
        tasks.Enqueue((client, news));
        if (carrying)
            return;
        carrying = true;
        try
        {
            while (tasks.TryDequeue(out var next) && !closing.IsCancellationRequested)
            {
                if (next.Client != engine)
                    continue;
                var done = await replies.Answer(next.News, next.News.Opening == session,
                    Operations(next.Client, next.News.Opening));
                if (done is not null && next.Client == engine)
                    Tell(EngineMethods.PickerDone, done);
            }
        }
        finally
        {
            carrying = false;
        }
    }

    private PickerOperations Operations(PickerEngine client, ulong opening)
    {
        bool Current() => client == engine && opening == session && !closing.IsCancellationRequested;
        return new(
            Deliver: (delivery, mark) => Deliver(client, delivery, mark),
            Copy: async (copy, mark) => await WriteCopy(copy.Text, copy.Html, copy.Rtf, mark,
                () => Current() && !suspended && AppWindow.IsVisible && GetForegroundWindow() == Handle)
                is DeliveryEffectCopied { Reason: null },
            Drag: drag => Current() && dragSource?.Supply(drag) is true,
            Capture: async (source, mark) =>
            {
                string? text = await CaptureText(source, mark);
                return Current() ? text : null;
            },
            Open: open => Uri.TryCreate(open.Uri, UriKind.Absolute, out var link) &&
                link.Scheme is "https" or "http" or "file" or "zotero"
                ? LaunchAsync(open.Uri, open.Page) : Task.FromResult(false),
            Reveal: Reveal,
            Read: read => OpenPreviewWindow(WinPreviewTarget.Reference(read.Item), read.Printed,
                libraryFile: openedLibrary?.File, fromPicker: AppWindow.IsVisible, words: read.Words),
            ChooseFile: choose => AskForFile(() => LibraryFilePicker.Pick(this,
                choose.Extensions.Select(ext => ext.TrimStart('.')).ToArray(), null, title: choose.Title)),
            SaveFile: save => AskForFile(() =>
            {
                var target = LibraryFilePicker.SaveCopy(this, save.Name, save.Title)?.Confirm(closing.Token, Current);
                if (target is { Replace: true } && !save.Replace)
                    throw new IOException();
                return target?.Path;
            }),
            Settings: page =>
            {
                if (page is null) OpenSettings(Search);
                else if (SettingsPageIdConverter.Parse(page) is { } destination) ShowSettingsPage(destination);
                else return false;
                return true;
            },
            Permission: Permission,
            Home: page =>
            {
                if (page == "cited-since-opening") return OpenIbisWindow(new HomeLibraryListIdCitedSinceOpening()) is not null;
                if (page == "add-reference") { OpenAddReference(); return true; }
                if (page == "check-library" && Named("cmd-CheckLibrary") is { } command &&
                    OpenIbisWindow(checkLibrary: true) is { } window)
                {
                    window.CheckFromPicker(command.Label);
                    return true;
                }
                if (page is not ("library" or "added-by-ai") || OpenIbisWindow() is not { } home) return false;
                if (page == "added-by-ai") home.ReviewAiAdditions();
                return true;
            },
            Chosen: works =>
            {
                if (works.Length == 0 || OpenIbisWindow() is not { } home) return false;
                home.ShowChosen(works.Select(work => work.Item).ToArray());
                return true;
            },
            ChooseLibrary: () => OfferLibraries(client),
            CheckDocument: async () =>
            {
                if (catalog is not { } opened) return false;
                var file = await AskForFile(() => LibraryFilePicker.Pick(this, opened.DocumentExtensions, null,
                    button: SettingsDeclaration.Text("choose")));
                if (!Current() || file is null || OpenIbisWindow(checkLibrary: true) is not { } home) return false;
                home.CheckDocument(file);
                return true;
            },
            Word: async request =>
            {
                if (!Current() || !AppWindow.IsVisible || captureSuperseded || openedFor is not { } target ||
                    capture != target || target.Window == 0 || suspended) return false;
                var document = openedDocument;
                HidePopup(returnFocus: true, forDelivery: true);
                for (int step = 0; step < 50 && GetForegroundWindow() == Handle; step++)
                    await Task.Delay(20, closing.Token);
                if (!Current() || AppWindow.IsVisible || captureSuperseded || capture != target ||
                    GetForegroundWindow() != target.Window)
                {
                    notificationArea?.Notify(SettingsDeclaration.Text("picker-word-not-done"));
                    return false;
                }
                var report = await WordPane.DocumentAsync(request, target.Window, document?.Identity, closing.Token);
                notificationArea?.Notify(report);
                return true;
            },
            PracticeComplete: EndPractice,
            Reload: ReloadLibrary,
            ResetPosition: () => PlacePopup(Handle, reset: true),
            Help: () => ShowSettingsPage(SettingsPageId.Shortcuts),
            Close: () => DismissPopup(returnFocus: true));
    }

    // WinUI asks for the data after the pointer has moved. Bind that
    // request to the drawing at pointer-down, even across a redraw.
    private void EnableDrag(UIElement source, Func<ulong?>? row = null)
    {
        (Gesture At, ulong? Row)? down = null;
        source.CanDrag = true;
        source.AddHandler(UIElement.PointerPressedEvent, new PointerEventHandler((_, _) =>
        {
            down = null;
            if (Drawn() is not { } at) return;
            var place = row?.Invoke();
            if (row is null || place is not null)
                down = (at, place);
        }), true);
        source.PointerCanceled += (_, _) => down = null;
        source.DropCompleted += (_, _) => draggingOut = false;
        source.DragStarting += async (_, args) =>
        {
            var held = down;
            down = null;
            if (held is not { } start || dragSource is not null || session != start.At.Opening ||
                scene is not { Searching: false, Panel: null } drawing || drawing.Number != start.At.Scene ||
                drawing.Field.Typed != typed || composing || editorRequest is not null || practice is not null ||
                drawing.Citation?.Replaces is not null || start.Row is null && drawing.Main is null)
            {
                args.Cancel = true;
                return;
            }
            var deferral = args.GetDeferral();
            try
            {
                var provider = new PickerDragSource(content =>
                {
                    if (!AppWindow.IsVisible || suspended) return false;
                    args.Data.RequestedOperation = DataPackageOperation.Copy;
                    Copying.Fill(args.Data, content.Text, content.Html, content.Rtf);
                    return true;
                });
                dragSource = provider;
                Press(start.At, new PickerTouchDrag(provider.Provider, start.Row));
                draggingOut = await provider.Ready.WaitAsync(TimeSpan.FromSeconds(8), closing.Token);
                args.Cancel = !draggingOut;
            }
            catch (Exception error) when (error is TimeoutException || IsShellError(error))
            {
                args.Cancel = true;
            }
            finally
            {
                dragSource = null;
                deferral.Complete();
            }
        };
    }

    private async Task<bool> Permission(PickerPermission permission)
    {
        switch (permission)
        {
            case PickerPermission.Paste:
                // Windows has no such grant. The paste switch lives under Citing.
                ShowSettingsPage(SettingsPageId.Citing);
                return true;
            case PickerPermission.Files:
                return await LaunchAsync("ms-settings:privacy-broadfilesystemaccess");
            case PickerPermission.ScreenRecording:
                return await LaunchAsync("ms-settings:privacy-graphicscaptureprogrammatic");
            default:
                return false;
        }
    }

    private async Task<string?> CaptureText(PickerCapture source, PickerGuard? guard)
    {
        switch (source)
        {
            case PickerCapture.Selection:
                return !captureSuperseded && openedFor == capture ? capture?.Selection : null;
            case PickerCapture.Clipboard when guard is { } start && Matches(start):
                var data = Clipboard.GetContent();
                if (!data.Contains(StandardDataFormats.Text)) return null;
                string text = await data.GetTextAsync().AsTask(closing.Token);
                return Matches(start) ? text : null;
            case PickerCapture.Photo when guard is { } photo && Matches(photo):
                var lines = await ScreenSnip.ReadCopiedAsync(closing.Token);
                return Matches(photo) ? string.Join('\n', lines) : null;
            case PickerCapture.Screen:
                using (var request = CancellationTokenSource.CreateLinkedTokenSource(closing.Token))
                {
                    if (screenSearch is not null) return null;
                    screenSearch = request;
                    try
                    {
                        AppWindow.Hide();
                        var result = await ScreenSnip.ReadAsync(Handle, request.Token);
                        return result is null ? null : string.Join('\n', result);
                    }
                    finally
                    {
                        if (screenSearch == request)
                        {
                            screenSearch = null;
                            if (!request.IsCancellationRequested) Activate();
                        }
                    }
                }
            default:
                return null;
        }
    }

    private async Task<string?> AskForFile(Func<string?> ask)
    {
        choosingLibraryFile = true;
        try
        {
            // Let the press return before the shell starts its modal loop.
            await Task.Yield();
            return ask();
        }
        finally
        {
            choosingLibraryFile = false;
            if (AppWindow.IsVisible && active)
                FocusPicker();
        }
    }

    // Bind the native mark between two comparisons with the original count.
    // After Begin, the native library checks it under the clipboard lock.
    private uint BeginWrite(NativeCapture? target, PickerGuard guard)
    {
        if (!Matches(guard)) return 0;
        NativePaste.Pressed(Handle, guard.Value);
        return Matches(guard) ? NativePaste.Begin(target, guard.Value) : 0;
    }

    private async Task<DeliveryEffect> WriteCopy(string text, string? html, string? rtf, PickerGuard guard, Func<bool> current)
    {
        if (!current() || text.Contains('\0')) return new DeliveryEffectStopped();
        uint request = BeginWrite(null, guard);
        if (request == 0) return new DeliveryEffectStopped();
        uint? receipt = await NativePaste.WriteAsync(request, text, html, rtf, false, false,
            () => current() && Matches(guard), closing.Token);
        return receipt switch
        {
            null => new DeliveryEffectStopped(),
            0 => new DeliveryEffectWriteFailed(),
            { } written => new DeliveryEffectCopied(NativePaste.CopyCurrent(written) ? null : CopyReason.ClipboardChanged),
        };
    }

    private async Task<PickerOutcomeDelivered> Deliver(PickerEngine client, PickerHandOver delivery, PickerGuard guard)
    {
        var outcome = await HandOver(client, delivery, guard);
        if (outcome.Effect is DeliveryEffectCopied { Reason: CopyReason.ClipboardChanged })
            return new(new DeliveryEffectStopped());
        if (outcome.Effect is DeliveryEffectPasteSent or DeliveryEffectWordInserted or DeliveryEffectCopied)
        {
            if (client == engine && guard.Current(Interlocked.Read(ref deliveryTurn)) &&
                outcome.Effect is DeliveryEffectCopied { Reason: null } && !delivery.Reopen && AppWindow.IsVisible)
                HidePopup(returnFocus: true, forDelivery: true);
            // The tray's recent citations follow the delivery, as on the Mac and GNOME.
            Enqueue(ReadSetupSettings);
            ibisWindow?.CitedChanged();
        }
        return outcome;
    }

    private async Task<PickerOutcomeDelivered> HandOver(PickerEngine client, PickerHandOver delivery, PickerGuard guard)
    {
        bool Current() => guard.Current(Interlocked.Read(ref deliveryTurn)) && client.Running && !closing.IsCancellationRequested;
        bool CanWrite() => Current() && AppWindow.IsVisible && GetForegroundWindow() == Handle;
        static PickerOutcomeDelivered Said(DeliveryEffect effect) => new(effect);

        if (!CanWrite() || !Matches(guard) || delivery.Text.Contains('\0') || practice is not null || suspended || delivery.Action == DeliveryAction.SendToEditor || delivery.Over is not null ||
            delivery.Before is not null || delivery.Word?.Change is not null)
            return Said(new DeliveryEffectStopped());
        if (demo is not null)
        {
            // The document takes the citation itself, so nothing is copied or pasted.
            HidePopup(returnFocus: true, forDelivery: true);
            demo.Insert(delivery);
            return Said(new DeliveryEffectPasteSent());
        }
        if (delivery.Action == DeliveryAction.Copy)
            return Said(await WriteCopy(delivery.Text, delivery.Html, delivery.Rtf, guard, CanWrite));

        // A paste that lost its destination cannot turn itself into a copy.
        var target = !captureSuperseded && openedFor == capture ? openedFor : null;
        var document = openedDocument;
        // Word can change documents without changing processes. A pinned
        // showing must still belong to its original document at delivery.
        async Task<bool> SameDocument(bool checkedByHelper = false)
        {
            if (document is null) return true;
            if (target is null || savedSettings?.Preferences.RecentCitations is not true)
                return false;
            var now = await WordHistory.ReadAsync(target.Window);
            if (now is not null) return now == document;
            // Only the Word helper independently verifies this exact digest
            // before it edits. Plain paste needs a positive answer here.
            if (checkedByHelper) return true;
            await Task.Delay(40);
            return await WordHistory.ReadAsync(target.Window) == document;
        }
        if (target?.Target is null || !await SameDocument(checkedByHelper: delivery.Word is not null) || !CanWrite())
            return Said(new DeliveryEffectStopped());

        PickerOutcomeDelivered outcome;
        if (delivery.Word is { } citation)
        {
            if (!Matches(guard)) return Said(new DeliveryEffectStopped());
            HidePopup(returnFocus: true, forDelivery: true);
            var word = await InsertInWord(citation, target, document?.Identity, Current, () => SameDocument(checkedByHelper: true));
            outcome = new(word switch
            {
                null => new DeliveryEffectStopped(),
                WordInsertionWritten or WordInsertionWrittenWithWarning => new DeliveryEffectWordInserted(),
                WordInsertionRefused or WordInsertionDamaged => new DeliveryEffectWriteFailed(),
                _ => new DeliveryEffectUnknown(PasteUncertainty.WordField),
            }, word);
        }
        else
        {
            uint request = BeginWrite(target, guard);
            if (request == 0) return Said(new DeliveryEffectStopped());
            uint? receipt = await NativePaste.WriteAsync(request, delivery.Text, delivery.Html, delivery.Rtf,
                true, delivery.GiveBack, () => CanWrite() && Matches(guard), closing.Token);
            if (receipt is null or 0)
                return Said(receipt is null ? new DeliveryEffectStopped() : new DeliveryEffectWriteFailed());
            HidePopup(returnFocus: true, forDelivery: true);
            bool same = await SameDocument();
            outcome = new(await Task.Run(() => NativePaste.Paste(receipt.Value, () => same && Current())));
        }
        if ((delivery.Reopen || outcome.Effect is DeliveryEffectStopped or DeliveryEffectWriteFailed) && Current())
            ReopenPinnedPicker();
        return outcome;
    }

    /// <summary>The live citation goes into Word itself. Nothing was sent when this answers null.</summary>
    private async Task<WordInsertion?> InsertInWord(PickerWordCitation citation, NativeCapture target, string? document,
        Func<bool> current, Func<Task<bool>> sameDocument)
    {
        // Activation crosses the input queue. Wait only while the picker is giving
        // up focus, and never reclaim it from a different window.
        bool Waiting() => current() && capture == target && !captureSuperseded && !AppWindow.IsVisible;
        long deadline = Environment.TickCount64 + 1000;
        while (target.Window != 0 && Waiting())
        {
            nint foreground = GetForegroundWindow();
            if (foreground == target.Window)
            {
                if (!await sameDocument() || !Waiting() || GetForegroundWindow() != target.Window)
                    break;
                return await WordPane.InsertAsync(citation, target.Window, document, closing.Token);
            }
            if (foreground != 0 && foreground != Handle || Environment.TickCount64 >= deadline)
                break;
            await Task.Delay(20, closing.Token);
        }
        // A failed check never writes to the clipboard and never sends Ctrl+V.
        return current() ? new WordInsertionRefused(WordRefusal.NotInFront) : null;
    }

    private void TellOutside(PickerScene shown)
    {
        if (!AppWindow.IsVisible && shown.Says.FirstOrDefault() is { Outside.Length: > 0 } say && shownSay != say.Id)
            notificationArea?.Notify(say.Outside);
    }
}
