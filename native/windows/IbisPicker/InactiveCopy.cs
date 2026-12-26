namespace IbisPicker;

// UI Automation can press Copy without activating the picker. A press that
// said Paste still needs activation even if the engine downgraded it to Copy.
internal readonly record struct InactiveCopy(long Revision, nint Foreground)
{
    internal bool Allows(long revision, nint foreground, DeliveryIntent intent, PickerDeliverResult grant) =>
        Revision == revision && Foreground != 0 && Foreground == foreground &&
        (intent is DeliveryIntentCopy or DeliveryIntentCopyBibliography
            or DeliveryIntentReturn { Shown: DeliveryAction.Copy }
            or DeliveryIntentReturnBibliography { Shown: DeliveryAction.Copy }) &&
        grant is { Plan.Action: DeliveryAction.Copy, Editor: null, Word: null, DestinationSend: null };
}
