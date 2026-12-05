import AppKit
import Carbon

enum PickerOpening {
    case launch(event: NSAppleEventDescriptor?, pendingToggle: Bool, afterUpdate: Bool = false, showRequested: Bool = false)
    case reopen

    var shouldShow: Bool {
        switch self {
        case .reopen:
            return true
        case let .launch(event, pendingToggle, afterUpdate, showRequested):
            // A queued CLI request opens the picker when the app answers it.
            guard !pendingToggle, !afterUpdate || showRequested else { return false }
            guard let event, event.eventClass == kCoreEventClass, event.eventID == kAEOpenApplication
            else { return true }
            return event.paramDescriptor(forKeyword: AEKeyword(keyAEPropData))?.enumCodeValue
                != AEKeyword(keyAELaunchedAsLogInItem)
        }
    }
}
