import AppKit
import Carbon
import XCTest
@testable import IbisNative

final class PickerOpeningTests: XCTestCase {
    func testAnOpenEventFromAnotherProcessShowsPicker() {
        let event = launchEvent()
        XCTAssertEqual(source(of: event), Int32(kAELocalProcess))
        XCTAssertTrue(PickerOpening.launch(event: event, pendingToggle: false).shouldShow)
    }

    func testAnOpenEventDeliveredByDirectCallShowsPicker() throws {
        let manager = NSAppleEventManager.shared()
        let receiver = DirectEventReceiver { event in
            event.setAttribute(NSAppleEventDescriptor(typeCode: AEEventClass(kCoreEventClass)),
                               forKeyword: AEKeyword(keyEventClassAttr))
            XCTAssertEqual(event.eventClass, AEEventClass(kCoreEventClass))
            XCTAssertEqual(self.source(of: event), Int32(kAEDirectCall))
            XCTAssertTrue(PickerOpening.launch(event: event, pendingToggle: false).shouldShow)
        }
        // Use a separate class so the test leaves AppKit's open handler installed.
        let testClass: AEEventClass = 0x49626973 // 'Ibis'
        let openID = AEEventID(kAEOpenApplication)
        manager.setEventHandler(receiver, andSelector: #selector(DirectEventReceiver.receive(_:reply:)),
                                forEventClass: testClass, andEventID: openID)
        defer { manager.removeEventHandler(forEventClass: testClass, andEventID: openID) }

        let request = launchEvent(eventClass: testClass, target: .currentProcess())
        _ = try request.sendEvent(options: .waitForReply, timeout: 1)
        XCTAssertTrue(receiver.didReceive)
    }

    func testLaunchWithoutAnAppleEventShowsPicker() {
        XCTAssertTrue(PickerOpening.launch(event: nil, pendingToggle: false).shouldShow)
    }

    func testReopeningShowsPicker() {
        XCTAssertTrue(PickerOpening.reopen.shouldShow)
    }

    func testLoginLaunchStaysQuiet() {
        let event = launchEvent()
        event.setParam(NSAppleEventDescriptor(enumCode: AEKeyword(keyAELaunchedAsLogInItem)),
                       forKeyword: AEKeyword(keyAEPropData))
        XCTAssertFalse(PickerOpening.launch(event: event, pendingToggle: false).shouldShow)
    }

    func testQueuedToggleOwnsPickerOpening() {
        XCTAssertFalse(PickerOpening.launch(event: launchEvent(), pendingToggle: true).shouldShow)
    }

    private func launchEvent(eventClass: AEEventClass = AEEventClass(kCoreEventClass),
                             target: NSAppleEventDescriptor? = nil) -> NSAppleEventDescriptor {
        NSAppleEventDescriptor(eventClass: eventClass, eventID: AEEventID(kAEOpenApplication),
                               targetDescriptor: target, returnID: AEReturnID(kAutoGenerateReturnID),
                               transactionID: AETransactionID(kAnyTransactionID))
    }

    private func source(of event: NSAppleEventDescriptor) -> Int32? {
        event.attributeDescriptor(forKeyword: AEKeyword(keyEventSourceAttr))?.int32Value
    }
}

private final class DirectEventReceiver: NSObject {
    private let inspect: (NSAppleEventDescriptor) -> Void
    private(set) var didReceive = false

    init(inspect: @escaping (NSAppleEventDescriptor) -> Void) {
        self.inspect = inspect
    }

    @objc func receive(_ event: NSAppleEventDescriptor, reply: NSAppleEventDescriptor) {
        didReceive = true
        inspect(event)
    }
}
