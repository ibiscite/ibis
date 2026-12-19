import ServiceManagement
import XCTest
@testable import IbisNative

final class LoginItemTests: XCTestCase {
    private enum Refusal: Error { case denied }

    func testLoginItemStatusDoesNotShowPendingRegistrationAsEnabled() {
        let registered = LoginItemStatus(.enabled)
        XCTAssertTrue(registered.isOn)
        XCTAssertTrue(registered.canToggle)

        let off = LoginItemStatus(.notRegistered)
        XCTAssertFalse(off.isOn)
        XCTAssertTrue(off.canToggle)

        let pending = LoginItemStatus(.requiresApproval)
        XCTAssertEqual(pending, .needsApproval)
        XCTAssertFalse(pending.isOn)
        XCTAssertFalse(pending.canToggle)

        // macOS 27.2.1 returned .notFound for a fresh, signed app bundle.
        let unregistered = LoginItemStatus(.notFound)
        XCTAssertEqual(unregistered, .off)
        XCTAssertFalse(unregistered.isOn)
        XCTAssertTrue(unregistered.canToggle)
    }

    @MainActor
    func testReadsAndRepeatedRequestsLeaveRegistrationAlone() {
        var actual = SMAppService.Status.notFound
        var operations: [Bool] = []
        let item = LoginItem(readStatus: { actual }, register: {
            operations.append(true)
            actual = .enabled
        }, unregister: {
            operations.append(false)
            actual = .notFound
        })

        item.refresh()
        item.setEnabled(false)
        XCTAssertEqual(item.status, .off)
        XCTAssertTrue(operations.isEmpty)

        item.setEnabled(true)
        item.setEnabled(true)
        XCTAssertEqual(item.status, .on)
        XCTAssertFalse(item.refused)
        XCTAssertEqual(operations, [true])

        item.setEnabled(false)
        XCTAssertEqual(item.status, .off)
        XCTAssertFalse(item.refused)
        XCTAssertEqual(operations, [true, false])
    }

    @MainActor
    func testPendingApprovalAndRefusedRemovalFollowSystemStatus() {
        var actual = SMAppService.Status.notRegistered
        var refusal = true
        var enableRequests = 0
        let item = LoginItem(readStatus: { actual }, register: {
            enableRequests += 1
            actual = .requiresApproval
            throw Refusal.denied
        }, unregister: {
            if refusal { throw Refusal.denied }
            actual = .notRegistered
        })

        item.setEnabled(true)
        item.setEnabled(true)
        XCTAssertEqual(enableRequests, 1)
        XCTAssertEqual(item.status, .needsApproval)
        XCTAssertFalse(item.refused)

        item.setEnabled(false)
        XCTAssertEqual(item.status, .needsApproval)
        XCTAssertTrue(item.refused)

        actual = .enabled
        item.refresh()
        XCTAssertEqual(item.status, .on)
        XCTAssertFalse(item.refused)

        refusal = false
        actual = .requiresApproval
        item.setEnabled(false)
        XCTAssertEqual(item.status, .off)
        XCTAssertFalse(item.refused)
    }

    @MainActor
    func testUnsuccessfulRegistrationKeepsSwitchOffAndReportsFailure() {
        let item = LoginItem(readStatus: { .notRegistered }, register: { throw Refusal.denied }, unregister: {
            XCTFail("A rejected registration leaves nothing to remove.")
        })
        item.setEnabled(true)
        XCTAssertEqual(item.status, .off)
        XCTAssertTrue(item.refused)
        let outcomes = SettingsRecommendedState(customisedText: "Customised", loginOff: .off,
                                                loginOn: .customised, loginUnconfirmed: .customised)
        XCTAssertEqual(item.recommendedState(outcomes), .customised)
    }

    @MainActor
    func testFirstRunTurnsLoginOnOnceAndThenLeavesTheChoiceToMacOS() {
        var actual = SMAppService.Status.notFound
        var registrations = 0
        let item = LoginItem(readStatus: { actual }, register: {
            registrations += 1
            actual = .enabled
        }, unregister: { actual = .notRegistered })
        let defaults = TestDefaults()

        item.applyDefaultOnce(defaults: defaults)
        XCTAssertEqual(item.status, .on)

        // Turned off later, it stays off across launches.
        item.setEnabled(false)
        item.applyDefaultOnce(defaults: defaults)
        XCTAssertEqual(item.status, .off)
        XCTAssertEqual(registrations, 1)
    }

    @MainActor
    func testResetRestoresOpenAtLoginDefault() {
        let outcomes = SettingsRecommendedState(customisedText: "Customised", loginOff: .customised,
                                                loginOn: .on, loginUnconfirmed: .customised)
        var actual = SMAppService.Status.notRegistered
        let item = LoginItem(readStatus: { actual }, register: { actual = .enabled }, unregister: {
            XCTFail("Reset should enable Open at Login.")
        })

        item.refresh()
        XCTAssertTrue(item.canResetToDefault)
        XCTAssertEqual(item.recommendedState(outcomes), .customised)
        item.resetToDefault()
        XCTAssertEqual(item.status, .on)
        XCTAssertEqual(item.recommendedState(outcomes), .on)
        XCTAssertFalse(item.canResetToDefault)

        actual = .requiresApproval
        item.refresh()
        XCTAssertFalse(item.canResetToDefault)
        XCTAssertEqual(item.recommendedState(outcomes), .customised)
    }
}
