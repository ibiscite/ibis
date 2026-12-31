using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Input;
using Windows.ApplicationModel.DataTransfer;
using StorageFile = Windows.Storage.StorageFile;

namespace IbisPicker;

// What only the window or Windows can do. The engine asks, this does it once, in order, and says what became of it.
public sealed partial class PickerWindow
{
    private readonly Queue<(PickerEngine Client, PickerTaskNews News)> tasks = new();
    private bool carrying;
    private readonly PanicReport? crashReport = PanicReport.Latest();

    // The daemon writes small, title-free local reports. Only enumerate
    // metadata until the matching copy button is pressed.
    private sealed record PanicReport(string Path, DateTime Modified)
    {
        internal ulong Written => (ulong)new DateTimeOffset(Modified).ToUnixTimeSeconds();

        internal static PanicReport? Latest()
        {
            if (WindowsLoginItem.TestProfile || !NativeLanguage.MayTouchOwn) return null;
            string? root = Environment.GetEnvironmentVariable("IBIS_CONFIG_DIR") ?? Environment.GetEnvironmentVariable("APPDATA");
            if (string.IsNullOrEmpty(root) || !System.IO.Path.IsPathFullyQualified(root)) return null;
            try
            {
                var folder = new DirectoryInfo(System.IO.Path.Combine(root, "com.ibiscite.ibis", "crash"));
                if (!folder.Exists || folder.Attributes.HasFlag(FileAttributes.ReparsePoint)) return null;
                var file = folder.EnumerateFiles("panic-*.txt").Where(f => !f.Attributes.HasFlag(FileAttributes.ReparsePoint))
                    .MaxBy(f => f.LastWriteTimeUtc);
                return file is null ? null : new PanicReport(file.FullName, file.LastWriteTimeUtc);
            }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return null; }
        }

        internal string? Read()
        {
            var file = new FileInfo(Path);
            if (!file.Exists || file.Attributes.HasFlag(FileAttributes.ReparsePoint) ||
                file.LastWriteTimeUtc != Modified || file.Length is 0 or > 65536) return null;
            using var reader = file.OpenText();
            string text = reader.ReadToEnd();
            return text.StartsWith("Ibis daemon panic\n", StringComparison.Ordinal) ? text : null;
        }
    }

    // The activation pipe and the paste worker can check a delivery without touching the window. Each cancellation
    // starts a new turn, and a delivery holds only in the turn of the press that asked for it.
    private long deliveryTurn;
    private PickerTasks replies = new();
    private PickerDragSource? dragSource;
    private bool draggingOut;
    private readonly SharePresenter pdfShare = new();

    private static async Task<StorageFile?> LocalPdf(string uri)
    {
        if (!Uri.TryCreate(uri, UriKind.Absolute, out var link) || !link.IsFile || link.IsUnc ||
            !System.IO.Path.IsPathFullyQualified(link.LocalPath) ||
            !string.Equals(System.IO.Path.GetExtension(link.LocalPath), ".pdf", StringComparison.OrdinalIgnoreCase))
            return null;
        return await StorageFile.GetFileFromPathAsync(link.LocalPath);
    }

    private static void GiveFile(DataPackage data, StorageFile file)
    {
        data.RequestedOperation = DataPackageOperation.Copy;
        data.SetStorageItems([file], readOnly: true);
    }

    private bool waitingForWord;

    private async Task<T> RunInWord<T>(Func<Task<T>> operation)
    {
        waitingForWord = true;
        try { return await operation(); }
        finally { waitingForWord = false; }
    }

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
        bool InFront() => Current() && !suspended && AppWindow.IsVisible && GetForegroundWindow() == Handle;
        return new(
            CopyFile: async (uri, mark) => InFront() && Matches(mark) && await LocalPdf(uri) is { } file &&
                Copying.Put(data =>
                {
                    GiveFile(data, file);
                    if (!InFront() || !Matches(mark)) throw new IOException();
                }),
            ShareFile: async uri => InFront() && await LocalPdf(uri) is { } file && InFront() &&
                pdfShare.Show(this, file.Name, data => GiveFile(data, file)),
            Deliver: (delivery, mark) => Deliver(client, delivery, mark),
            Copy: async (copy, mark) => await WriteCopy(copy.Text, copy.Html, copy.Rtf, mark,
                () => Current() && !suspended && AppWindow.IsVisible && GetForegroundWindow() == Handle)
                is DeliveryEffectCopied { Reason: null },
            Drag: drag => Current() && dragSource?.Supply(drag) is true,
            Capture: async (source, mark) =>
            {
                var answer = await CaptureText(source, mark, Current);
                return Current() ? answer : new PickerOutcomeFailed();
            },
            Open: open => Uri.TryCreate(open.Uri, UriKind.Absolute, out var link) &&
                link.Scheme is "https" or "http" or "file" or "zotero"
                ? LaunchAsync(open.Uri, open.Page) : Task.FromResult(false),
            Reveal: Reveal,
            QuickLook: QuickLookPdfAsync,
            Share: works =>
            {
                if (works.Length == 0 || OpenIbisWindow() is not { } home) return false;
                home.ShareDraft(works.Select(work => work.Item).ToArray());
                return true;
            },
            Read: read => OpenPreviewWindow(WinPreviewTarget.Reference(read.Item) with { Attachment = read.Attachment }, read.Printed,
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
                if (page == "add-reference") return OpenAddReference();
                if (page == "check-library" && OpenIbisWindow(checkLibrary: true) is { } window)
                {
                    window.CheckFromPicker();
                    return true;
                }
                if (page is not ("library" or "added-by-ai") || OpenIbisWindow() is not { } home) return false;
                if (page == "added-by-ai") home.ReviewAiAdditions();
                return true;
            },
            Chosen: works =>
            {
                if (works.Length == 0 || shareChoice is not { } pending || ibisWindow is not { } home ||
                    !pending.TrySetResult(works.Select(work => work.Item).ToArray())) return false;
                HidePopup();
                BringForward(home, true);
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
                    capture != target || target.Window == 0 || suspended) return new PickerOutcomeFailed();
                var document = openedDocument;
                HidePopup(returnFocus: true, forDelivery: true);
                for (int step = 0; step < 50 && GetForegroundWindow() == Handle; step++)
                    await Task.Delay(20, closing.Token);
                if (!Current() || AppWindow.IsVisible || captureSuperseded || capture != target ||
                    GetForegroundWindow() != target.Window)
                {
                    notificationArea?.Notify(SettingsDeclaration.Text("picker-word-not-done"));
                    return new PickerOutcomeFailed();
                }
                var (ok, report) = await RunInWord(() => WordPane.DocumentAsync(request, target.Window, document?.Identity, closing.Token));
                // Windows may keep a notification to itself: a refusal is said in the picker, and so is
                // what is left to settle, such as a citation kept in the old style. Each has its own line.
                string[] said = report.Split('\n', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
                if (ok ? said.Length > 1 : report != SettingsDeclaration.Text("claim-word-unknown"))
                    return new PickerOutcomeText(string.Join(' ', said));
                notificationArea?.Notify(report);
                return ok ? new PickerOutcomeDone() : new PickerOutcomeFailed();
            },
            PracticeComplete: task => EndPractice(task),
            UseOwnLibrary: () => EndPractice(ownLibrary: true),
            LocateLibrary: () =>
            {
                if (!CanChooseLibraryFile || savedSettings is not { LibraryExtensions.Length: > 0 } ||
                    openedLibrary is not { Condition: PickerLibraryCondition.Missing, File: { } missing }) return false;
                ChooseLibraryFile(this, missing: missing);
                return true;
            },
            EnableLogin: async () => Current() && AppWindow.IsVisible &&
                await WindowsLoginItem.UpdateAsync(true) is { IsOn: true },
            RestartUpdate: async version =>
            {
                var update = await client.AppUpdatesAsync(new UpdatesRequestRead(), closing.Token);
                if (!Current() || !AppWindow.IsVisible || update.State != UpdatesState.Ready || update.ManagedBy is not null ||
                    update.Version != version || SettingsUpdates.ReadyVersion != version || Search.Text.Length > 0 ||
                    composing || scene?.Citation is not null || handingOff) return false;
                return SettingsUpdates.Relaunch();
            },
            CopyCrashReport: async (written, guard) =>
            {
                bool Active() => Current() && AppWindow.IsVisible && GetForegroundWindow() == Handle;
                if (!Active() || !Matches(guard) || crashReport is not { } report || report.Written != written ||
                    report.Read() is not { } text) return false;
                return await WriteCopy(text, null, null, guard, Active) is DeliveryEffectCopied { Reason: null };
            },
            Reload: TryReloadLibrary,
            ResetPosition: () => PlacePopup(Handle, reset: true),
            Help: ShowKeyHelp,
            Close: () => DismissPopup(returnFocus: true),
            // Writer's add-on finds its own document, and the place the cursor had.
            Away: async () =>
            {
                if (!Current() || !AppWindow.IsVisible) return false;
                HidePopup(returnFocus: true, forDelivery: true);
                for (int step = 0; step < 50 && GetForegroundWindow() == Handle; step++)
                    await Task.Delay(20, closing.Token);
                return Current() && !AppWindow.IsVisible;
            },
            Back: () => { if (Current()) ReopenPinnedPicker(); });
    }

    // WinUI asks for the data after the pointer has moved. Bind that
    // request to the drawing at pointer-down, even across a redraw.
    private void EnableDrag(UIElement source, Func<(ulong Index, bool File)?>? row = null)
    {
        (Gesture At, ulong? Row, bool File)? down = null;
        source.CanDrag = true;
        source.AddHandler(UIElement.PointerPressedEvent, new PointerEventHandler((_, _) =>
        {
            down = null;
            if (Drawn() is not { } at) return;
            var place = row?.Invoke();
            if (row is null || place is not null)
                down = (at, place?.Index, place?.File == true);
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
                drawing.Citation?.Replaces is not null || start.Row is null && Named(drawing.Main) is not { Off: null })
            {
                args.Cancel = true;
                return;
            }
            var deferral = args.GetDeferral();
            try
            {
                args.AllowedOperations = DataPackageOperation.Copy;
                string? uri = null;
                var provider = new PickerDragSource(content =>
                {
                    if (!AppWindow.IsVisible || suspended || start.File != (content.FileUri is not null)) return false;
                    if (start.File)
                    {
                        uri = content.FileUri;
                        return true;
                    }
                    args.Data.RequestedOperation = DataPackageOperation.Copy;
                    Copying.Fill(args.Data, content.Text, content.Html, content.Rtf);
                    return true;
                });
                dragSource = provider;
                Press(start.At, start.File && start.Row is { } index
                    ? new PickerTouchDragFile(provider.Provider, index)
                    : new PickerTouchDrag(provider.Provider, start.Row));
                args.Cancel = !await provider.Ready.WaitAsync(TimeSpan.FromSeconds(8), closing.Token);
                if (!args.Cancel && uri is not null)
                {
                    var pdf = await LocalPdf(uri).WaitAsync(TimeSpan.FromSeconds(5), closing.Token);
                    args.Cancel = pdf is null || !AppWindow.IsVisible || suspended || session != start.At.Opening;
                    if (!args.Cancel) GiveFile(args.Data, pdf!);
                }
                draggingOut = !args.Cancel;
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

    private async Task<PickerOutcome> CaptureText(PickerCapture source, PickerGuard? guard, Func<bool> current)
    {
        if (!AppWindow.IsVisible) return new PickerOutcomeFailed();
        try
        {
            switch (source)
            {
                case PickerCapture.Selection when !captureSuperseded && openedFor == capture && capture?.Selection is { Length: > 0 } selected:
                    return new PickerOutcomeText(selected);
                case PickerCapture.Clipboard or PickerCapture.ClipboardMatch when guard is { } start && Matches(start):
                    var data = Clipboard.GetContent();
                    if (!data.Contains(StandardDataFormats.Text)) break;
                    string text = await data.GetTextAsync().AsTask(closing.Token);
                    if (Matches(start) && text.Length > 0) return new PickerOutcomeText(text);
                    break;
                case PickerCapture.Screenshot when guard is { } photo && Matches(photo):
                    var lines = await ScreenSnip.ReadCopiedAsync(closing.Token);
                    if (Matches(photo)) return new PickerOutcomeText(string.Join('\n', lines));
                    break;
                case PickerCapture.Photo:
                    return await ReadPagePhotoAsync(current);
                case PickerCapture.Screen when screenSearch is null:
                    using (var request = CancellationTokenSource.CreateLinkedTokenSource(closing.Token))
                    {
                        screenSearch = request;
                        try
                        {
                            AppWindow.Hide();
                            var result = await ScreenSnip.ReadAsync(Handle, request.Token);
                            return result is null ? new PickerOutcomeDone() : new PickerOutcomeText(string.Join('\n', result));
                        }
                        finally
                        {
                            if (screenSearch == request)
                            {
                                screenSearch = null;
                                if (current() && !request.IsCancellationRequested)
                                {
                                    AppWindow.Show();
                                    ActivateScreenResult(targetWindow);
                                    FocusPicker();
                                }
                            }
                        }
                    }
            }
        }
        catch (ScreenSnip.UnavailableException error) when (error.Word == "ocrLanguage")
        {
            return new PickerOutcomeNoReader();
        }
        return new PickerOutcomeFailed();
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
        // A paste checks the original sequence under the native clipboard lock,
        // where it can account for the previous paste restoring the saved copy.
        bool Valid() => target is null ? Matches(guard) : guard.Current(Interlocked.Read(ref deliveryTurn));
        if (!Valid()) return 0;
        NativePaste.Pressed(Handle, guard.Value);
        return Valid() ? NativePaste.Begin(target, guard.Value) : 0;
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
        if (outcome.Effect is DeliveryEffectPasteSent or DeliveryEffectWordInserted
            or DeliveryEffectCopied { Reason: not CopyReason.ClipboardChanged })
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

        bool correction = delivery is { Over: { } } or { Word.Change: { } };
        if (!CanWrite() || delivery.Action != DeliveryAction.Paste && !Matches(guard) || delivery.Text.Contains('\0') || practice is not null || suspended ||
            delivery.Action == DeliveryAction.SendToEditor || delivery.Before is not null ||
            correction && (delivery.Action != DeliveryAction.Paste || demo is not null))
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
        if (target?.Target is null || delivery.Word is null && !await SameDocument() || !CanWrite())
            return Said(new DeliveryEffectStopped());

        PickerOutcomeDelivered outcome;
        if (delivery.Over is { } over)
        {
            if (delivery.Word is not null || citationField is not { } field || target != capture ||
                captureSuperseded || !Matches(guard)) return Said(new DeliveryEffectStopped());
            HidePopup(returnFocus: true, forDelivery: true);
            bool SameTarget() => Current() && capture == target && !captureSuperseded && !AppWindow.IsVisible;
            for (int step = 0; step < 50 && SameTarget() && GetForegroundWindow() == Handle; step++)
                await Task.Delay(20, closing.Token);
            outcome = Said(await field.ReplaceAsync(over, delivery.Text,
                () => SameTarget() && FocusedField(target.Window) == field.Handle));
        }
        else if (delivery.Word is { } citation)
        {
            if (citation.Change is not null && (offeredWord?.Citation is null || wordReader is null ||
                !WordHistory.CanRead(target, targetWindow, savedSettings?.Preferences.WordFields == true, null)))
                return Said(new DeliveryEffectStopped());
            if (wordReader is null || !CanWrite() || capture != target || captureSuperseded || !Matches(guard))
                return Said(new DeliveryEffectStopped());
            using var reader = wordReader;
            wordReader = null;
            HidePopup(returnFocus: true, forDelivery: true);
            var word = await RunInWord(() => InsertInWord(citation, target, reader, Current, () => SameDocument(checkedByHelper: true)));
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
                true, delivery.GiveBack, CanWrite, closing.Token);
            if (receipt is null or 0)
                return Said(receipt is null ? new DeliveryEffectStopped() : new DeliveryEffectWriteFailed());
            HidePopup(returnFocus: true, forDelivery: true);
            bool same = await SameDocument();
            outcome = new(await Task.Run(() => same && Current()
                ? NativePaste.Paste(receipt.Value, Current) : new DeliveryEffectStopped()));
        }
        if ((delivery.Reopen || outcome.Effect is DeliveryEffectStopped or DeliveryEffectWriteFailed) && Current())
        {
            if (delivery.Word is not null && GetForegroundWindow() == target.Window)
            {
                var next = await WordPane.ReadAsync(target.Window, document?.Identity, closing.Token);
                if (Current()) wordReader = next;
                else next?.Dispose();
            }
            if (Current()) ReopenPinnedPicker();
        }
        return outcome;
    }

    /// <summary>The live citation goes into Word itself. Nothing was sent when this answers null.</summary>
    private async Task<WordInsertion?> InsertInWord(PickerWordCitation citation, NativeCapture target, WordPane.Reader reader,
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
                return await reader.InsertAsync(citation, closing.Token);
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
