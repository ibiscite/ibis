import AppKit
import Carbon
import XCTest
@testable import IbisNative

final class PickerOpeningTests: XCTestCase {
    private let suite = "IbisPickerOpeningTests.\(UUID().uuidString)"

    override func tearDown() {
        UserDefaults(suiteName: suite)?.removePersistentDomain(forName: suite)
        super.tearDown()
    }

    func testOpenApplicationEventShowsPicker() {
        XCTAssertTrue(PickerOpening.launch(event: launchEvent(), pendingToggle: false).shouldShow)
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

    func testUpdateRelaunchStaysQuietOnce() throws {
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        let now = Date()
        UpdateRelaunch.mark(defaults: defaults, build: "1", now: now)
        let afterUpdate = UpdateRelaunch.consume(defaults: defaults, build: "2", now: now)
        XCTAssertTrue(afterUpdate)
        XCTAssertFalse(PickerOpening.launch(event: launchEvent(), pendingToggle: false, afterUpdate: afterUpdate).shouldShow)
        XCTAssertFalse(UpdateRelaunch.consume(defaults: defaults, build: "2", now: now))
    }

    func testFailedOrExpiredUpdateDoesNotHidePicker() throws {
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        let now = Date()
        UpdateRelaunch.mark(defaults: defaults, build: "1", now: now)
        XCTAssertFalse(UpdateRelaunch.consume(defaults: defaults, build: "1", now: now))
        UpdateRelaunch.mark(defaults: defaults, build: "1", now: now)
        XCTAssertFalse(UpdateRelaunch.consume(defaults: defaults, build: "2", now: now.addingTimeInterval(301)))
        XCTAssertFalse(UpdateRelaunch.consume(defaults: defaults, build: "2", now: now))
    }

    func testExplicitShowOverrulesUpdateRelaunch() {
        XCTAssertTrue(PickerOpening.launch(event: launchEvent(), pendingToggle: false,
                                           afterUpdate: true, showRequested: true).shouldShow)
    }

    private func launchEvent() -> NSAppleEventDescriptor {
        NSAppleEventDescriptor(eventClass: AEEventClass(kCoreEventClass), eventID: AEEventID(kAEOpenApplication),
                               targetDescriptor: nil, returnID: AEReturnID(kAutoGenerateReturnID),
                               transactionID: AETransactionID(kAnyTransactionID))
    }
}
