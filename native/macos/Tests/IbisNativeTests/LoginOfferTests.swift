import ServiceManagement
import XCTest
@testable import IbisNative

final class LoginOfferTests: XCTestCase {
    private enum Refusal: Error { case denied }

    @MainActor
    func testThirdDeliveryMakesOfferAvailableAcrossInstances() throws {
        try withOffer { offer, defaults in
            XCTAssertFalse(offer.shouldShow(for: .off))
            offer.recordCitationDelivery()
            offer.recordCitationDelivery()

            let reopened = LoginOffer(defaults: defaults)
            XCTAssertFalse(reopened.shouldShow(for: .off))
            reopened.recordCitationDelivery()

            let eligible = LoginOffer(defaults: defaults)
            XCTAssertTrue(eligible.shouldShow(for: .off))
            XCTAssertFalse(eligible.shouldShow(for: .on))
            XCTAssertFalse(eligible.shouldShow(for: .needsApproval))
            XCTAssertFalse(eligible.shouldShow(for: .unavailable))
        }
    }

    @MainActor
    func testNotNowRetiresOfferWithoutRegistering() throws {
        try withOffer { offer, defaults in
            let item = LoginItem(readStatus: { .notRegistered }, register: {
                XCTFail("Not Now should leave the login item alone.")
            }, unregister: {
                XCTFail("Not Now should leave the login item alone.")
            })

            for _ in 0..<3 { offer.recordCitationDelivery() }
            offer.answer(.notNow, using: item)

            let reopened = LoginOffer(defaults: defaults)
            reopened.recordCitationDelivery()
            XCTAssertFalse(reopened.shouldShow(for: .off))
        }
    }

    @MainActor
    func testTurnOnUsesTheLoginItemAndRetiresTheOffer() throws {
        try withOffer { offer, defaults in
            var actual = SMAppService.Status.notRegistered
            let item = LoginItem(readStatus: { actual }, register: {
                actual = .enabled
            }, unregister: {
                actual = .notRegistered
            })

            for _ in 0..<3 { offer.recordCitationDelivery() }
            offer.answer(.turnOn, using: item)
            XCTAssertEqual(item.status, .on)

            item.setEnabled(false)
            XCTAssertEqual(item.status, .off)
            XCTAssertFalse(LoginOffer(defaults: defaults).shouldShow(for: item.status))
        }
    }

    @MainActor
    func testRefusedRegistrationAlsoRetiresTheOffer() throws {
        try withOffer { offer, defaults in
            let item = LoginItem(readStatus: { .notRegistered }, register: {
                throw Refusal.denied
            }, unregister: {
                XCTFail("A rejected registration leaves nothing to remove.")
            })

            for _ in 0..<3 { offer.recordCitationDelivery() }
            offer.answer(.turnOn, using: item)
            XCTAssertTrue(item.refused)
            XCTAssertEqual(item.status, .off)
            XCTAssertFalse(LoginOffer(defaults: defaults).shouldShow(for: item.status))
        }
    }

    @MainActor
    private func withOffer(_ check: (LoginOffer, UserDefaults) -> Void) throws {
        let suite = "IbisNativeTests.LoginOffer.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        check(LoginOffer(defaults: defaults), defaults)
    }
}
