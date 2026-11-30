import CIbisNative

/// The same refusal words go in the picker before Return and in the copy notice.
enum PickerPasteFeedback {
    /// The recheck at Return can revoke an offered paste. A shown Copy stays Copy.
    static func decisionAtReturn(shown: IbisDelivery?, current: IbisDelivery?) -> IbisDelivery {
        guard let current else { return IbisPasteUnavailable }
        return current == IbisPasted ? shown ?? IbisCopied : current
    }

    static func noticeReason(_ decision: IbisDelivery?) -> PickerNoticeCopyReason? {
        switch decision {
        case nil, IbisPasted, IbisCopied: nil
        case IbisPasteOff: .pasteOff
        case IbisNoTarget: .noTarget
        case IbisCopyOnly: .copyOnly
        case IbisTargetChanged: .targetChanged
        case IbisSecureField: .secureField
        case IbisSecureInput: .secureInput
        case IbisNoPermission: .noPermission
        case IbisAccessibilityRequired: .accessibilityRequired
        case IbisSelectionNotShown: .selectionNotShown
        default: .unavailable
        }
    }

    static func reason(_ decision: IbisDelivery?) -> String? {
        let word: PickerWord
        switch decision {
        case nil, IbisPasted, IbisCopied: return nil
        case IbisPasteOff: word = .pasteOff
        case IbisNoTarget: word = .pasteNoTarget
        case IbisCopyOnly: word = .pasteCopyOnly
        case IbisTargetChanged: word = .pasteTargetChanged
        case IbisSecureField: word = .pasteSecureField
        case IbisSecureInput: word = .pasteSecureInput
        case IbisNoPermission: word = .pasteNoPermission
        case IbisAccessibilityRequired: word = .pasteAccessibilityRequired
        case IbisSelectionNotShown: word = .pasteSelectionNotShown
        default: word = .pasteUnavailable
        }
        return PickerWords.text(word)
    }

    static func copied(_ decision: IbisDelivery) -> String {
        if decision == IbisClipboardChanged { return PickerWords.text(.copiedClipboardChanged) }
        guard let reason = reason(decision) else { return PickerWords.text(.copied) }
        return PickerWords.text(.copiedWithReason, reason)
    }
}
