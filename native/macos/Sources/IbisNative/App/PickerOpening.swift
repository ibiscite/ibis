import AppKit
import Carbon

enum PickerOpening {
    case launch(loginItem: Bool, pendingToggle: Bool, afterUpdate: Bool = false, showRequested: Bool = false)
    case reopen

    /// Whether macOS opened Ibis as a login item. Read while the launch event is
    /// current: AppKit owns that descriptor and may reuse it later. Only an Apple
    /// event has a class; asking a null descriptor for one raises an Objective-C
    /// exception, and one that unwinds through a Swift task breaks later main-actor checks.
    static func launchedAsLoginItem(_ event: NSAppleEventDescriptor?) -> Bool {
        guard let event, event.descriptorType == typeAppleEvent,
              event.eventClass == kCoreEventClass, event.eventID == kAEOpenApplication else { return false }
        return event.paramDescriptor(forKeyword: AEKeyword(keyAEPropData))?.enumCodeValue
            == AEKeyword(keyAELaunchedAsLogInItem)
    }

    var shouldShow: Bool {
        switch self {
        case .reopen:
            return true
        case let .launch(loginItem, pendingToggle, afterUpdate, showRequested):
            // A queued CLI request opens the picker when the app answers it.
            guard !pendingToggle, !afterUpdate || showRequested else { return false }
            return !loginItem
        }
    }
}
