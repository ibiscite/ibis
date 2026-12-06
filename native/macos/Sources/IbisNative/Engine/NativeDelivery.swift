import CIbisNative

extension IbisDelivery {
    /// Translate the C ABI's proof or refusal into its wire value.
    var copyReason: CopyReason? {
        switch self {
        case IbisPasted, IbisCopied: nil
        case IbisPasteOff: .pasteOff
        case IbisNoTarget: .noTarget
        case IbisCopyOnly: .copyOnly
        case IbisTargetChanged: .targetChanged
        case IbisSecureField: .secureField
        case IbisSecureInput: .secureInput
        case IbisNoPermission: .noPermission
        case IbisAccessibilityRequired: .accessibilityRequired
        case IbisSelectionNotShown: .selectionNotShown
        case IbisClipboardChanged: .clipboardChanged
        case IbisPasteExpired: .pasteExpired
        case IbisCitationNotSelected: .citationNotSelected
        default: .pasteUnavailable
        }
    }
}
