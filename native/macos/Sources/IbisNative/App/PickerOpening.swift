import AppKit
import Carbon

enum PickerOpening {
    case launch(event: NSAppleEventDescriptor?, pendingToggle: Bool)
    case reopen

    var shouldShow: Bool {
        switch self {
        case .reopen:
            return true
        case let .launch(event, pendingToggle):
            // A queued CLI request opens the picker when the app answers it.
            guard !pendingToggle else { return false }
            guard let event, event.eventClass == kCoreEventClass, event.eventID == kAEOpenApplication
            else { return true }
            return event.paramDescriptor(forKeyword: AEKeyword(keyAEPropData))?.enumCodeValue
                != AEKeyword(keyAELaunchedAsLogInItem)
        }
    }
}
