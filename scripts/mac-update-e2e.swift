import AppKit
import Carbon

// Ibis stays idle on its normal login-item launch, with the picker closed.
let url = URL(fileURLWithPath: CommandLine.arguments[1])
let event = NSAppleEventDescriptor(
    eventClass: AEEventClass(kCoreEventClass), eventID: AEEventID(kAEOpenApplication),
    targetDescriptor: nil, returnID: AEReturnID(kAutoGenerateReturnID), transactionID: AETransactionID(kAnyTransactionID)
)
event.setParam(NSAppleEventDescriptor(enumCode: AEKeyword(keyAELaunchedAsLogInItem)),
               forKeyword: AEKeyword(keyAEPropData))
let configuration = NSWorkspace.OpenConfiguration()
configuration.appleEvent = event
configuration.activates = false
configuration.promptsUserIfNeeded = false
NSWorkspace.shared.openApplication(at: url, configuration: configuration) { app, error in
    guard let app else {
        FileHandle.standardError.write(Data("Ibis launch failed: \(String(describing: error))\n".utf8))
        exit(1)
    }
    print(app.processIdentifier)
    exit(0)
}
RunLoop.main.run(until: Date(timeIntervalSinceNow: 30))
exit(1)
