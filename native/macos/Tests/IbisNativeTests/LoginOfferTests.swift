import CIbisNative
import ServiceManagement
import XCTest
@testable import IbisNative

final class LoginOfferTests: XCTestCase {
    @MainActor
    func testDeliveryCountRecordsOnlyCompletedPastesAndIntentionalCopies() throws {
        let defaults = MemoryPreferences()
        let item = LoginItem(readStatus: { .notRegistered }, register: {}, unregister: {})
        let offer = LoginOffer(loginItem: item, defaults: defaults)

        offer.recordCitationDelivery(DeliveryReceipt(copiedText: nil, countsForLogin: true, effect: .pasteSent,
                                                      fix: nil, keepDraft: false, needsAttention: false, sayOutside: false, show: true, text: "Paste sent."))
        offer.recordCitationDelivery(DeliveryReceipt(copiedText: nil, countsForLogin: true, effect: .copied(reason: nil),
                                                      fix: nil, keepDraft: false, needsAttention: false, sayOutside: false, show: false, text: "Copied."))
        offer.recordCitationDelivery(DeliveryReceipt(copiedText: nil, countsForLogin: false, effect: .writeFailed,
                                                      fix: nil, keepDraft: true, needsAttention: true, sayOutside: true, show: true, text: "Try again."))
        XCTAssertEqual(LoginOffer(loginItem: item, defaults: defaults).completedDeliveries, 2)
    }

    @MainActor
    func testRegistrationIsExplicitAndDeliveryCountSurvivesRelaunch() async throws {
        let defaults = MemoryPreferences()
        var actual = SMAppService.Status.notRegistered
        let item = LoginItem(readStatus: { actual }, register: { actual = .enabled }, unregister: {})
        let offer = LoginOffer(loginItem: item, defaults: defaults)
        for _ in 0..<3 {
            offer.recordCitationDelivery(DeliveryReceipt(copiedText: nil, countsForLogin: true, effect: .pasteSent,
                fix: nil, keepDraft: false, needsAttention: false, sayOutside: false, show: false, text: "Paste sent."))
        }
        XCTAssertTrue(offer.canRegister())
        let relaunched = LoginOffer(loginItem: item, defaults: defaults)
        XCTAssertEqual(relaunched.completedDeliveries, 3)
        XCTAssertEqual(actual, .notRegistered)
        relaunched.register()
        XCTAssertFalse(relaunched.canRegister())
    }
}
