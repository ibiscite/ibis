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
    func testPickerOffersLoginAfterThreeRealDeliveriesAndRemembersDismissal() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let defaults = MemoryPreferences()
        var actual = SMAppService.Status.notRegistered
        let item = LoginItem(readStatus: { actual }, register: {
            XCTFail("Not Now should leave the login item alone.")
        }, unregister: {})
        let offer = LoginOffer(loginItem: item, defaults: defaults)
        var receipt: UInt32 = 1
        var writes = 0
        var decision = DeliveryEffect.pasteSent
        let store = PickerStore(engine: fixture.client(), loginOffer: offer, writeCitation: { _ in
            writes += 1
            return receipt
        }, nativePasteDecision: { _, _ in decision })
        defer { store.dismiss() }

        var offerIsVisible: Bool { store.engineNotice?.prompt == .openAtLogin }

        store.present(app: nil)
        try await eventually { store.catalog != nil && !store.isOpening }
        if store.screen?.empty?.kind == .practiceOffer {
            store.startPractice()
            try await eventually { store.practicing && store.settled }
            store.type("shannon")
            try await eventually { store.settled && store.practiceResult?.preview != nil }
            store.deliver()
            try await eventually { store.practiceResult?.completed != nil }
            XCTAssertEqual(writes, 0)
            XCTAssertFalse(offerIsVisible)
        }

        store.file = fixture.library
        func openRealPicker() async throws {
            store.present(app: fixture.opening.app)
            try await eventually { store.libraryReady && store.settled }
        }
        func requestDelivery() async throws {
            store.type("lantern")
            try await eventually { store.settled && store.canRun(.deliver) }
            let previousWrites = writes
            store.deliver(.copy)
            try await eventually { writes > previousWrites && !store.isDelivering }
        }

        for _ in 0..<2 {
            try await openRealPicker()
            XCTAssertFalse(offerIsVisible)
            try await requestDelivery()
        }
        try await openRealPicker()
        XCTAssertFalse(offerIsVisible)
        receipt = 0
        try await requestDelivery()

        try await openRealPicker()
        XCTAssertFalse(offerIsVisible)
        receipt = 1
        try await requestDelivery()

        actual = .enabled
        try await openRealPicker()
        XCTAssertFalse(offerIsVisible)
        actual = .requiresApproval
        try await openRealPicker()
        XCTAssertFalse(offerIsVisible)

        actual = .notRegistered
        decision = .copied(reason: .copyOnly)
        try await openRealPicker()
        store.type("lantern")
        try await eventually { store.settled && store.canRun(.deliver) }
        XCTAssertEqual(store.screen?.deliveryPlan.action, .copy)
        XCTAssertEqual(store.screen?.deliveryPlan.reason, .copyOnly)
        XCTAssertNil(store.engineNotice?.status, "A remembered Copy Only choice needs no recovery notice.")

        decision = .copied(reason: .noPermission)
        try await openRealPicker()
        store.type("lantern")
        try await eventually { store.settled && store.canRun(.deliver) }
        XCTAssertEqual(store.engineNotice?.kind, .copy)
        XCTAssertEqual(store.engineNotice?.status?.fix, .allowPaste)
        XCTAssertFalse(offerIsVisible, "Unexpected copy fallback takes precedence over the login offer.")
        // Nothing was delivered, so the next opening would resume "lantern"; clear it for an empty picker.
        store.type("")
        try await eventually { store.settled && store.query.isEmpty }

        decision = .pasteSent
        try await openRealPicker()
        // Offers wait for the empty picker, before any typing.
        try await eventually { store.settled && offerIsVisible }
        store.dismissNotice(try XCTUnwrap(store.engineNotice))
        try await eventually { store.settled && !offerIsVisible }

        try await openRealPicker()
        XCTAssertFalse(offerIsVisible)
        XCTAssertEqual(offer.completedDeliveries, 3)
        XCTAssertEqual(writes, 4)

        let relaunched = PickerStore(engine: fixture.client(), file: fixture.library,
                                     loginOffer: LoginOffer(loginItem: item, defaults: defaults),
                                     nativePasteDecision: { _, _ in .pasteSent })
        defer { relaunched.dismiss() }
        relaunched.present(app: fixture.opening.app)
        try await eventually { relaunched.libraryReady && relaunched.settled }
        relaunched.type("lantern")
        try await eventually { relaunched.settled && relaunched.canRun(.deliver) }
        XCTAssertNil(relaunched.engineNotice?.prompt)
    }

}
