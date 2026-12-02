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
        UpdateRelaunch.mark(defaults: defaults, build: "1", now: now, granted: true)
        let afterUpdate = UpdateRelaunch.consume(defaults: defaults, build: "2", now: now, granted: true) != nil
        XCTAssertTrue(afterUpdate)
        XCTAssertFalse(PickerOpening.launch(event: launchEvent(), pendingToggle: false, afterUpdate: afterUpdate).shouldShow)
        XCTAssertNil(UpdateRelaunch.consume(defaults: defaults, build: "2", now: now, granted: true))
    }

    func testUpdateRelaunchComparesTheAccessibilityGrant() throws {
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        let now = Date()
        XCTAssertNil(UpdateRelaunch.lastGrantCheck(defaults: defaults))

        UpdateRelaunch.mark(defaults: defaults, build: "1", now: now, granted: true)
        let kept = try XCTUnwrap(UpdateRelaunch.consume(defaults: defaults, build: "2", now: now, granted: true))
        XCTAssertFalse(kept.lost)

        UpdateRelaunch.mark(defaults: defaults, build: "2", now: now, granted: true)
        let lost = try XCTUnwrap(UpdateRelaunch.consume(defaults: defaults, build: "3", now: now, granted: false))
        XCTAssertTrue(lost.lost)
        XCTAssertEqual(UpdateRelaunch.lastGrantCheck(defaults: defaults),
                       .init(fromBuild: "2", toBuild: "3", before: true, after: false, date: now))

        // Never granted before the update is not a lost grant.
        UpdateRelaunch.mark(defaults: defaults, build: "3", now: now, granted: false)
        XCTAssertFalse(try XCTUnwrap(UpdateRelaunch.consume(defaults: defaults, build: "4", now: now, granted: false)).lost)

        // A marker without the grant records it as unknown.
        defaults.set(["previousBuild": "4", "date": now], forKey: UpdateRelaunch.markerKey)
        let unknown = try XCTUnwrap(UpdateRelaunch.consume(defaults: defaults, build: "5", now: now, granted: false))
        XCTAssertNil(unknown.before)
        XCTAssertFalse(unknown.lost)
        XCTAssertNil(UpdateRelaunch.lastGrantCheck(defaults: defaults)?.before)
    }

    func testFailedOrExpiredUpdateDoesNotHidePicker() throws {
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        let now = Date()
        UpdateRelaunch.mark(defaults: defaults, build: "1", now: now, granted: true)
        XCTAssertNil(UpdateRelaunch.consume(defaults: defaults, build: "1", now: now, granted: true))
        UpdateRelaunch.mark(defaults: defaults, build: "1", now: now, granted: true)
        XCTAssertNil(UpdateRelaunch.consume(defaults: defaults, build: "2", now: now.addingTimeInterval(301), granted: true))
        XCTAssertNil(UpdateRelaunch.consume(defaults: defaults, build: "2", now: now, granted: true))
        XCTAssertNil(UpdateRelaunch.lastGrantCheck(defaults: defaults))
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
