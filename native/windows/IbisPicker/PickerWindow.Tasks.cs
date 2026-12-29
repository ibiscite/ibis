using Microsoft.UI.Xaml.Controls;

namespace IbisPicker;

// What only the window or Windows can do. The engine asks, this does it once, in order, and says what became of it.
public sealed partial class PickerWindow
{
    private readonly Queue<(PickerEngine Client, PickerTaskNews News)> tasks = new();
    private bool carrying;

    // The activation pipe and the paste worker can check a delivery without touching the window. Each cancellation
    // starts a new turn, and a delivery holds only in the turn of the press that asked for it.
    private long deliveryTurn;
    private long pressedTurn;
    // The window in front at the press, when UI Automation presses a button without activating the picker.
    private nint pressedOver;
    private ulong presses;

    // A delivery that failed while the window was hidden is told by the tray, once the scene says what happened.
    private HashSet<ulong>? toldBefore;

    internal void CancelDelivery() => Interlocked.Increment(ref deliveryTurn);

    private void BeginPress()
    {
        pressedTurn = Interlocked.Read(ref deliveryTurn);
        pressedOver = PickerHasFocus ? 0 : GetForegroundWindow();
        NativePaste.Pressed(Handle, ++presses);
    }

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
                PickerOutcome outcome;
                try
                {
                    outcome = await Perform(next.Client, next.News);
                }
                catch (Exception error) when (IsShellError(error))
                {
                    // A delivery may have gone out before it failed, so it is never called undone.
                    outcome = next.News.Task is PickerTaskDeliver
                        ? new PickerOutcomeDelivered(new DeliveryEffectUnknown(PasteUncertainty.NoAnswer))
                        : new PickerOutcomeFailed();
                }
                if (next.Client == engine)
                    Tell(EngineMethods.PickerDone, new PickerDone(next.News.Id, outcome));
            }
        }
        finally
        {
            carrying = false;
        }
    }

    private async Task<PickerOutcome> Perform(PickerEngine client, PickerTaskNews news)
    {
        // Asked for by an opening that has gone.
        if (news.Opening != session || client != engine)
            return news.Task is PickerTaskDeliver ? new PickerOutcomeDelivered(new DeliveryEffectStopped()) : new PickerOutcomeFailed();
        switch (news.Task)
        {
            case PickerTaskDeliver { Delivery: var delivery }:
                return await Deliver(client, delivery);
            case PickerTaskCopy copy:
                return Finished(await WriteCopy(copy.Text, copy.Html, copy.Rtf, () => !closing.IsCancellationRequested)
                    is DeliveryEffectCopied);
            case PickerTaskOpen open:
                return Finished(await LaunchAsync(open.Uri, open.Page));
            case PickerTaskReveal reveal:
                return Finished(Reveal(reveal.Uri));
            case PickerTaskRead read:
                OpenPreviewWindow(WinPreviewTarget.Reference(read.Item), read.Printed, libraryFile: openedLibrary?.File,
                    fromPicker: AppWindow.IsVisible, words: read.Words);
                return new PickerOutcomeDone();
            case PickerTaskChooseFile choose:
                return new PickerOutcomeChosen(await AskForFile(() =>
                    LibraryFilePicker.Pick(this, choose.Extensions, null, button: choose.Title)));
            case PickerTaskSaveFile save:
                return new PickerOutcomeChosen(await AskForFile(() =>
                    LibraryFilePicker.SaveCopy(this, save.Name)?.Confirm(closing.Token)?.Path));
            case PickerTaskSettings settings:
                if (SettingsPageIdConverter.Parse(settings.Page) is { } page)
                    ShowSettingsPage(page);
                else
                    OpenSettings(Search);
                return new PickerOutcomeDone();
            case PickerTaskPermission { Permission: PickerPermission.Paste }:
                // Windows has no such grant. The paste switch lives under Citing.
                ShowSettingsPage(SettingsPageId.Citing);
                return new PickerOutcomeDone();
            case PickerTaskPermission { Permission: PickerPermission.Files }:
                return Finished(await LaunchAsync("ms-settings:privacy-broadfilesystemaccess"));
            case PickerTaskClose:
                DismissPopup(returnFocus: true);
                return new PickerOutcomeDone();
            default:
                return new PickerOutcomeFailed();
        }

        static PickerOutcome Finished(bool done) => done ? new PickerOutcomeDone() : new PickerOutcomeFailed();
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

    // Until the hand-over names its press, the last one stands for it.
    private async Task<DeliveryEffect> WriteCopy(string text, string? html, string? rtf, Func<bool> current, CopyReason? reason = null)
    {
        uint? receipt = await NativePaste.WriteAsync(NativePaste.Begin(null, presses), text, html, rtf, false, false, current, closing.Token);
        return receipt switch
        {
            null => new DeliveryEffectStopped(),
            0 => new DeliveryEffectWriteFailed(),
            { } written => new DeliveryEffectCopied(NativePaste.CopyCurrent(written) ? reason : CopyReason.ClipboardChanged),
        };
    }

    private async Task<PickerOutcomeDelivered> Deliver(PickerEngine client, PickerHandOver delivery)
    {
        toldBefore = scene?.Says.Select(say => say.Id).ToHashSet() ?? [];
        var outcome = await HandOver(client, delivery);
        if (outcome.Effect is DeliveryEffectPasteSent or DeliveryEffectWordInserted or DeliveryEffectCopied)
        {
            // The tray's recent citations follow the delivery, as on the Mac and GNOME.
            Enqueue(ReadSetupSettings);
            ibisWindow?.CitedChanged();
        }
        if (AppWindow.IsVisible)
            toldBefore = null;
        return outcome;
    }

    private async Task<PickerOutcomeDelivered> HandOver(PickerEngine client, PickerHandOver delivery)
    {
        long turn = pressedTurn;
        bool Current() => turn == Interlocked.Read(ref deliveryTurn) && client.Running && !closing.IsCancellationRequested;
        bool CanWrite() => Current() && AppWindow.IsVisible &&
            (PickerHasFocus || pressedOver != 0 && pressedOver == GetForegroundWindow());
        static PickerOutcomeDelivered Said(DeliveryEffect effect) => new(effect);

        // An editor's own request has no way back through a hand-over yet.
        if (!CanWrite() || delivery.Action == DeliveryAction.SendToEditor)
            return Said(new DeliveryEffectStopped());
        if (demo is not null)
        {
            // The document takes the citation itself, so nothing is copied or pasted.
            HidePopup(returnFocus: true, forDelivery: true);
            demo.Insert(delivery);
            return Said(new DeliveryEffectPasteSent());
        }
        if (delivery.Action == DeliveryAction.Copy)
            return Said(await WriteCopy(delivery.Text, delivery.Html, delivery.Rtf, CanWrite));

        // A summon since the engine opened retargets the picker: until it reopens for the new app, this only copies.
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
        CopyReason? refusal = target is null ? CopyReason.TargetChanged
            : target.Target is null ? CopyReason.NoTarget
            // Windows can't put a paste over given text.
            : delivery.Over is not null ? CopyReason.PasteUnavailable
            : !await SameDocument(checkedByHelper: delivery.Word is not null) ? CopyReason.TargetChanged : null;
        if (refusal is not null)
            return Said(await WriteCopy(delivery.Text, delivery.Html, delivery.Rtf, CanWrite, refusal));
        if (!CanWrite())
            return Said(new DeliveryEffectStopped());

        PickerOutcomeDelivered outcome;
        if (delivery.Word is { } citation)
        {
            HidePopup(returnFocus: true, forDelivery: true);
            var word = await InsertInWord(citation, target!, document?.Identity, Current, () => SameDocument(checkedByHelper: true));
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
            uint? receipt = await NativePaste.WriteAsync(NativePaste.Begin(target, presses),
                delivery.Text, delivery.Html, delivery.Rtf, true, delivery.GiveBack, CanWrite, closing.Token);
            if (receipt is null or 0)
                return Said(receipt is null ? new DeliveryEffectStopped() : new DeliveryEffectWriteFailed());
            HidePopup(returnFocus: true, forDelivery: true);
            bool same = await SameDocument();
            outcome = new(await Task.Run(() => NativePaste.Paste(receipt.Value, () => same && Current())));
        }
        if (delivery.Reopen && Current())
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
        if (toldBefore is not { } before || AppWindow.IsVisible)
            return;
        if (shown.Says.FirstOrDefault(say => say.Kind == PickerSayKind.Problem && !before.Contains(say.Id)) is not { } problem)
            return;
        toldBefore = null;
        // Without a tray icon the window comes back with the problem, and leaves the keyboard where it is.
        if (notificationArea?.Notify(problem.Text) is not true)
            ReopenPinnedPicker();
    }
}
