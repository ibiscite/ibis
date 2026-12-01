import AppKit
import Carbon

enum PickerOpening {
    case launch(event: NSAppleEventDescriptor?, showRequested: Bool, pendingToggle: Bool)
    case reopen

    var shouldShow: Bool {
        switch self {
        case .reopen:
            return true
        case let .launch(event, showRequested, pendingToggle):
            // A queued CLI request opens the picker when the app answers it.
            guard !pendingToggle else { return false }
            guard let event, event.eventClass == kCoreEventClass, event.eventID == kAEOpenApplication
            else { return showRequested }
            let launchKind = event.paramDescriptor(forKeyword: AEKeyword(keyAEPropData))?.enumCodeValue
            guard launchKind != AEKeyword(keyAELaunchedAsLogInItem) else { return false }
            // AppKit can synthesize this event when the executable starts without a Finder open.
            let source = event.attributeDescriptor(forKeyword: AEKeyword(keyEventSourceAttr))?.int32Value
            return showRequested || source == Int32(kAELocalProcess)
        }
    }
}
