namespace IbisPicker;

// The upper half retires a press on Escape, focus loss or another summon, even
// if nobody changed the clipboard. Windows reserves sequence zero for failure.
internal readonly record struct PickerGuard(ulong Value)
{
    internal static PickerGuard? Capture(long turn, uint sequence) =>
        sequence == 0 ? null : new(((ulong)turn << 32) | sequence);

    internal bool Current(long turn) => (uint)(Value >> 32) == (uint)turn;
    internal bool Matches(long turn, uint sequence) => Capture(turn, sequence) == this;
}

// The Windows drag can finish before the engine answers. A reply can fill
// only the data package of the gesture that requested it.
internal sealed class PickerDragSource(Func<PickerDragResult, bool> fill)
{
    private readonly TaskCompletionSource<bool> ready = new(TaskCreationOptions.RunContinuationsAsynchronously);
    internal Task<bool> Ready => ready.Task;
    internal string Provider { get; } = Guid.NewGuid().ToString("N");

    internal bool Supply(PickerTaskDrag drag)
    {
        if (Provider != drag.Provider || Ready.IsCompleted) return false;
        bool filled = false;
        try { return filled = fill(drag.Content); }
        finally { ready.TrySetResult(filled); }
    }
}

// One per engine connection, across openings. Claim an id before any await.
// A failed operation spends the id too. A lost delivery answer is never a retry.
internal sealed class PickerTasks
{
    private readonly HashSet<string> claimed = [];

    internal async Task<PickerDone?> Answer(PickerTaskNews news, bool current, PickerOperations operations)
    {
        if (!claimed.Add(news.Id))
            return null;
        PickerOutcome outcome;
        try
        {
            outcome = current ? await operations.Perform(news) : news.Task is PickerTaskDeliver
                ? new PickerOutcomeDelivered(new DeliveryEffectStopped()) : new PickerOutcomeFailed();
        }
        catch (Exception)
        {
            outcome = news.Task is PickerTaskDeliver
                ? new PickerOutcomeDelivered(new DeliveryEffectUnknown(PasteUncertainty.NoAnswer))
                : new PickerOutcomeFailed();
        }
        return new PickerDone(news.Id, outcome);
    }
}

// Both the window and the contract tests must supply every native operation.
// This is the only dispatch table, including requests no desktop caller owns.
internal sealed record PickerOperations(
    Func<PickerHandOver, PickerGuard, Task<PickerOutcomeDelivered>> Deliver,
    Func<PickerTaskCopy, PickerGuard, Task<bool>> Copy,
    Func<string, PickerGuard, Task<bool>> CopyFile,
    Func<string, Task<bool>> ShareFile,
    Func<PickerTaskDrag, bool> Drag,
    Func<PickerCapture, PickerGuard?, Task<PickerOutcome>> Capture,
    Func<PickerTaskOpen, Task<bool>> Open,
    Func<string, bool> Reveal,
    Func<PickerTaskRead, bool> Read,
    Func<PickerTaskQuickLook, Task<bool>> QuickLook,
    Func<PickedWork[], bool> Share,
    Func<PickerTaskChooseFile, Task<string?>> ChooseFile,
    Func<PickerTaskSaveFile, Task<string?>> SaveFile,
    Func<string?, bool> Settings,
    Func<PickerPermission, Task<bool>> Permission,
    Func<string, bool> Home,
    Func<PickedWork[], bool> Chosen,
    Func<Task<bool>> ChooseLibrary,
    Func<Task<bool>> CheckDocument,
    Func<PickerTaskWord, Task<PickerOutcome>> Word,
    Func<PickerTaskPracticeComplete, bool> PracticeComplete,
    Func<Task<bool>> EnableLogin, Func<string, Task<bool>> RestartUpdate,
    Func<ulong, PickerGuard, Task<bool>> CopyCrashReport, Func<bool> LocateLibrary, Func<bool> UseOwnLibrary,
    Func<Task<bool>> Reload, Action ResetPosition, Func<Task<bool>> Help, Action Close,
    Func<Task<bool>> Away, Action Back)
{
    internal async Task<PickerOutcome> Perform(PickerTaskNews news)
    {
        PickerGuard? guard = news.ClipboardGuard is { } value ? new PickerGuard(value) : null;
        static PickerOutcome Finished(bool ok) => ok ? new PickerOutcomeDone() : new PickerOutcomeFailed();
        switch (news.Task)
        {
            case PickerTaskDeliver send:
                return guard is { } mark ? await Deliver(send.Delivery, mark)
                    : new PickerOutcomeDelivered(new DeliveryEffectStopped());
            case PickerTaskCopy copy:
                return Finished(guard is { } start && await Copy(copy, start));
            case PickerTaskCapture capture:
                if (capture.Source is PickerCapture.Clipboard or PickerCapture.ClipboardMatch or PickerCapture.Screenshot
                    && guard is null) return new PickerOutcomeFailed();
                return await Capture(capture.Source, guard);
            case PickerTaskQuickLook preview: return Finished(await QuickLook(preview));
            case PickerTaskShare share: return Finished(Share(share.Works));
            case PickerTaskCopyFile file:
                return Finished(guard is { } sequence && await CopyFile(file.Uri, sequence));
            case PickerTaskShareFile shareFile: return Finished(await ShareFile(shareFile.Uri));
            case PickerTaskRestart:
                return new PickerOutcomeFailed();
            case PickerTaskOpen open: return Finished(await Open(open));
            case PickerTaskReveal reveal: return Finished(Reveal(reveal.Uri));
            case PickerTaskRead read: return Finished(Read(read));
            case PickerTaskChooseFile choose: return new PickerOutcomeChosen(await ChooseFile(choose));
            case PickerTaskSaveFile save: return new PickerOutcomeChosen(await SaveFile(save));
            case PickerTaskSettings settings: return Finished(Settings(settings.Page));
            case PickerTaskPermission permission: return Finished(await Permission(permission.Permission));
            case PickerTaskHome home: return Finished(Home(home.Page));
            case PickerTaskChooseLibrary: return Finished(await ChooseLibrary());
            case PickerTaskWord word: return await Word(word);
            case PickerTaskCheckDocument: return Finished(await CheckDocument());
            case PickerTaskPracticeComplete practice: return Finished(PracticeComplete(practice));
            case PickerTaskReload: return Finished(await Reload());
            case PickerTaskResetPosition: ResetPosition(); break;
            case PickerTaskHelp: return Finished(await Help());
            case PickerTaskUseOwnLibrary: return Finished(UseOwnLibrary());
            case PickerTaskLocateLibrary: return Finished(LocateLibrary());
            case PickerTaskEnableLogin: return Finished(await EnableLogin());
            case PickerTaskRestartUpdate update: return Finished(await RestartUpdate(update.Version));
            case PickerTaskCopyCrashReport report:
                return Finished(guard is { } count && await CopyCrashReport(report.Written, count));
            case PickerTaskAway: return Finished(await Away());
            case PickerTaskBack: Back(); break;
            case PickerTaskClose: Close(); break;
            case PickerTaskChosen chosen: return Finished(Chosen(chosen.Works));
            case PickerTaskDrag drag: return Finished(Drag(drag));
            default: throw new InvalidDataException(nameof(news.Task));
        }
        return new PickerOutcomeDone();
    }
}
