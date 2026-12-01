import CIbisNative
import ServiceManagement
import XCTest
@testable import IbisNative

final class LoginOfferTests: XCTestCase {
    @MainActor
    func testDeliveryCountRecordsOnlyCompletedPastesAndIntentionalCopies() throws {
        let suite = "IbisNativeTests.LoginOffer.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let item = LoginItem(readStatus: { .notRegistered }, register: {}, unregister: {})
        let offer = LoginOffer(loginItem: item, defaults: defaults)

        offer.recordCitationDelivery(IbisPasted, copyOnly: false, shown: IbisPasted, decision: IbisPasted)
        offer.recordCitationDelivery(IbisCopied, copyOnly: true, shown: IbisPasted, decision: IbisPasted)
        XCTAssertEqual(offer.completedDeliveries, 2)

        offer.recordCitationDelivery(nil, copyOnly: true, shown: IbisCopyOnly, decision: IbisCopyOnly)
        offer.recordCitationDelivery(IbisCopied, copyOnly: false, shown: IbisPasted, decision: IbisPasted)
        offer.recordCitationDelivery(IbisCopied, copyOnly: false, shown: IbisPasted, decision: IbisNoTarget)
        offer.recordCitationDelivery(IbisCopied, copyOnly: false,
                                     shown: IbisAccessibilityRequired, decision: IbisAccessibilityRequired)
        offer.recordCitationDelivery(IbisClipboardChanged, copyOnly: false, shown: IbisPasted, decision: IbisPasted)
        XCTAssertEqual(offer.completedDeliveries, 2)

        offer.recordCitationDelivery(IbisCopied, copyOnly: false, shown: IbisCopyOnly, decision: IbisCopyOnly)
        XCTAssertEqual(LoginOffer(loginItem: item, defaults: defaults).completedDeliveries, 3)
    }

    @MainActor
    func testPickerOffersLoginAfterThreeRealDeliveriesAndRemembersDismissal() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let suite = "IbisNativeTests.LoginOffer.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        var actual = SMAppService.Status.notRegistered
        let item = LoginItem(readStatus: { actual }, register: {
            XCTFail("Not Now should leave the login item alone.")
        }, unregister: {})
        let offer = LoginOffer(loginItem: item, defaults: defaults)
        var receipt: UInt32 = 1
        var writes = 0
        var decision = IbisCopied
        let store = PickerStore(engine: fixture.client(), loginOffer: offer, writeCitation: { _ in
            writes += 1
            return receipt
        }, nativePasteDecision: { _, _, _ in decision })
        defer { store.dismiss() }

        var offerIsVisible: Bool { store.engineNotice?.prompt == .openAtLogin }

        store.present(app: nil)
        try await eventually { store.catalog != nil && !store.isOpening }
        if store.screen?.empty?.kind == .practiceOffer {
            store.startPractice()
            try await eventually { store.practicing && store.settled }
            store.type("lantern")
            try await eventually { store.settled && store.practiceResult?.preview != nil }
            store.deliver()
            try await eventually { store.practiceResult?.completed != nil }
            XCTAssertEqual(writes, 0)
            XCTAssertFalse(offerIsVisible)
        }

        store.file = fixture.library
        func openRealPicker() async throws {
            store.present(app: nil)
            try await eventually { store.libraryReady && store.settled }
        }
        func requestDelivery() async throws {
            store.type("lantern")
            try await eventually { store.settled && store.canRun(.deliver) }
            let previousWrites = writes
            store.deliver(copyOnly: true)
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
        let grid = PickerGrid(s: store.scale)
        let heightWithoutNotice = store.height(grid)

        actual = .notRegistered
        decision = IbisCopyOnly
        try await openRealPicker()
        XCTAssertEqual(store.engineNotice?.kind, .copy)
        XCTAssertEqual(store.engineNotice?.text, PickerPasteFeedback.reason(IbisCopyOnly))
        XCTAssertEqual(store.height(grid), heightWithoutNotice + grid.status, accuracy: 1)

        decision = IbisCopied
        try await openRealPicker()
        XCTAssertTrue(offerIsVisible)
        XCTAssertEqual(store.height(grid), heightWithoutNotice + grid.status, accuracy: 1)
        store.type("lantern")
        try await eventually { store.query == "lantern" && store.settled }
        XCTAssertTrue(offerIsVisible)
        store.dismissNotice(try XCTUnwrap(store.engineNotice))
        try await eventually { store.settled && !offerIsVisible }

        try await openRealPicker()
        XCTAssertFalse(offerIsVisible)
        XCTAssertEqual(offer.completedDeliveries, 3)
        XCTAssertEqual(writes, 4)

        let relaunched = PickerStore(engine: fixture.client(), file: fixture.library,
                                     loginOffer: LoginOffer(loginItem: item, defaults: defaults),
                                     nativePasteDecision: { _, _, _ in IbisCopied })
        defer { relaunched.dismiss() }
        relaunched.present(app: nil)
        try await eventually { relaunched.libraryReady && relaunched.settled }
        XCTAssertNil(relaunched.engineNotice?.prompt)
    }

}
