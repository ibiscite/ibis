namespace IbisPicker;

// The activation pipe and the paste worker can check a press without touching the window.
internal sealed class DeliveryPresses
{
    internal sealed record Press(ulong Id, long Input, string? Editor, long? Started, nint? Background);
    private long revision;
    private Press? pending;

    internal static bool Copies(PickerRowAction action) => action is
        PickerRowAction.CopyCitation or PickerRowAction.CopyEntry or PickerRowAction.CopyKey or PickerRowAction.CopyDoi
        or PickerRowAction.CopyBibtex or PickerRowAction.CopyRis or PickerRowAction.CopyCslJson or PickerRowAction.CopyLink
        or PickerRowAction.CopyAtTimestamp or PickerRowAction.CopyAiQuestion or PickerRowAction.CopySelection
        or PickerRowAction.CopyPdfPath;

    internal ulong Revision => (ulong)Interlocked.Read(ref revision);

    internal Press Begin(long input, string? editor, nint? background = null) =>
        pending = new Press((ulong)Interlocked.Increment(ref revision), input, editor, PickerEngine.TimingStart(), background);

    internal void Cancel() => Interlocked.Increment(ref revision);

    internal bool Current(Press press) => press.Id == Revision;

    // UI Automation can click a visible Copy without activating the picker.
    // A Paste downgraded to Copy still needs activation.
    internal bool AllowsInactiveCopy(Press press, nint foreground, DeliveryIntent intent, PickerDeliverResult grant) =>
        Current(press) && press.Editor is null && foreground != 0 && press.Background == foreground &&
        (intent is DeliveryIntentCopy or DeliveryIntentCopyBibliography
            or DeliveryIntentReturn { Shown: DeliveryAction.Copy }
            or DeliveryIntentReturnBibliography { Shown: DeliveryAction.Copy }) &&
        grant is { Plan.Action: DeliveryAction.Copy, Editor: null, Word: null, DestinationSend: null, AuthorizeSend: not true };

    internal Press? Answer(ulong id)
    {
        if (pending is not { } press || press.Id != id || !Current(press))
            return null;
        pending = null;
        return press;
    }

    // Only a busy clipboard leaves the native request and its original count unspent.
    internal static async Task<uint?> WriteAsync(Func<bool> current, Func<uint> write, CancellationToken token)
    {
        while (current())
        {
            token.ThrowIfCancellationRequested();
            uint receipt = write();
            if (receipt != uint.MaxValue)
                return receipt == 0 && !current() ? null : receipt;
            await Task.Delay(10, token);
        }
        return null;
    }

    internal void Deactivated(bool ownWindow, bool handingOff)
    {
        if (!ownWindow && !handingOff)
            Cancel();
    }
}
