import CIbisNative
import ServiceManagement
import XCTest
@testable import IbisNative

final class LoginOfferTests: XCTestCase {
    private enum Refusal: Error { case denied }

    @MainActor
    func testThirdDeliveryMakesOfferAvailableAcrossInstances() throws {
        try withOffer { offer, defaults, item in
            XCTAssertFalse(offer.shouldShow(for: .off))
            recordPaste(in: offer)
            recordPaste(in: offer)

            let reopened = LoginOffer(loginItem: item, defaults: defaults)
            XCTAssertFalse(reopened.shouldShow(for: .off))
            recordPaste(in: reopened)

            let eligible = LoginOffer(loginItem: item, defaults: defaults)
            XCTAssertTrue(eligible.shouldShow(for: .off))
            XCTAssertFalse(eligible.shouldShow(for: .on))
            XCTAssertFalse(eligible.shouldShow(for: .needsApproval))
            XCTAssertFalse(eligible.shouldShow(for: .unavailable))
        }
    }

    @MainActor
    func testFailedPasteAndMissingReceiptDoNotCount() throws {
        try withOffer { offer, _, _ in
            recordPaste(in: offer)
            recordPaste(in: offer)

            offer.recordCitationDelivery(nil, copyOnly: true, shown: IbisCopyOnly, decision: IbisCopyOnly)
            XCTAssertFalse(offer.shouldShow(for: .off))
            offer.recordCitationDelivery(IbisCopied, copyOnly: false, shown: IbisPasted, decision: IbisPasted)
            XCTAssertFalse(offer.shouldShow(for: .off))
            offer.recordCitationDelivery(IbisCopied, copyOnly: false, shown: IbisPasted, decision: IbisNoTarget)
            XCTAssertFalse(offer.shouldShow(for: .off))
            offer.recordCitationDelivery(IbisCopied, copyOnly: false,
                                         shown: IbisAccessibilityRequired, decision: IbisAccessibilityRequired)
            XCTAssertFalse(offer.shouldShow(for: .off))
            offer.recordCitationDelivery(IbisClipboardChanged, copyOnly: false, shown: IbisPasted, decision: IbisPasted)
            XCTAssertFalse(offer.shouldShow(for: .off))

            recordPaste(in: offer)
            XCTAssertTrue(offer.shouldShow(for: .off))
        }
    }

    @MainActor
    func testExplicitAndConfiguredCopiesCount() throws {
        try withOffer { offer, _, _ in
            offer.recordCitationDelivery(IbisCopied, copyOnly: true, shown: IbisPasted, decision: IbisPasted)
            XCTAssertFalse(offer.shouldShow(for: .off))
            offer.recordCitationDelivery(IbisCopied, copyOnly: false, shown: IbisCopyOnly, decision: IbisCopyOnly)
            XCTAssertFalse(offer.shouldShow(for: .off))
            offer.recordCitationDelivery(IbisCopied, copyOnly: false, shown: IbisPasteOff, decision: IbisPasteOff)
            XCTAssertTrue(offer.shouldShow(for: .off))
        }
    }

    @MainActor
    func testNotNowRetiresOfferWithoutRegistering() throws {
        try withOffer { offer, defaults, _ in
            let item = LoginItem(readStatus: { .notRegistered }, register: {
                XCTFail("Not Now should leave the login item alone.")
            }, unregister: {
                XCTFail("Not Now should leave the login item alone.")
            })

            for _ in 0..<3 { recordPaste(in: offer) }
            LoginOffer(loginItem: item, defaults: defaults).answer(.notNow)

            let reopened = LoginOffer(loginItem: item, defaults: defaults)
            recordPaste(in: reopened)
            XCTAssertFalse(reopened.shouldShow(for: .off))
        }
    }

    @MainActor
    func testTurnOnUsesTheLoginItemAndRetiresTheOffer() throws {
        try withOffer { offer, defaults, _ in
            var actual = SMAppService.Status.notRegistered
            let item = LoginItem(readStatus: { actual }, register: {
                actual = .enabled
            }, unregister: {
                actual = .notRegistered
            })

            for _ in 0..<3 { recordPaste(in: offer) }
            LoginOffer(loginItem: item, defaults: defaults).answer(.turnOn)
            XCTAssertEqual(item.status, .on)

            item.setEnabled(false)
            XCTAssertEqual(item.status, .off)
            XCTAssertFalse(LoginOffer(loginItem: item, defaults: defaults).shouldShow(for: item.status))
        }
    }

    @MainActor
    func testRefusedRegistrationAlsoRetiresTheOffer() throws {
        try withOffer { offer, defaults, _ in
            let item = LoginItem(readStatus: { .notRegistered }, register: {
                throw Refusal.denied
            }, unregister: {
                XCTFail("A rejected registration leaves nothing to remove.")
            })

            for _ in 0..<3 { recordPaste(in: offer) }
            LoginOffer(loginItem: item, defaults: defaults).answer(.turnOn)
            XCTAssertTrue(item.refused)
            XCTAssertEqual(item.status, .off)
            XCTAssertFalse(LoginOffer(loginItem: item, defaults: defaults).shouldShow(for: item.status))
        }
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
        let store = PickerStore(engine: fixture.client(), loginOffer: offer, nativeWriteCitation: { _, _ in
            writes += 1
            return receipt
        }, nativePasteDecision: { _, _, _ in decision })
        defer { store.dismiss() }

        var offerIsVisible: Bool {
            if case .loginOffer = store.noticeLine { return true }
            return false
        }

        store.present(app: nil)
        try await eventually { store.catalog != nil && !store.isOpening }
        if store.emptyState == .practiceOffer {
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
            try await eventually { store.settled && store.canDeliver }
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
        guard case .problem(let problem) = store.noticeLine else {
            return XCTFail("The existing copy notice should occupy the notice line.")
        }
        XCTAssertEqual(problem.text, PickerPasteFeedback.reason(IbisCopyOnly))
        XCTAssertEqual(store.height(grid), heightWithoutNotice + grid.status, accuracy: 1)

        decision = IbisCopied
        try await openRealPicker()
        XCTAssertTrue(offerIsVisible)
        XCTAssertEqual(store.height(grid), heightWithoutNotice + grid.status, accuracy: 1)
        store.type("lantern")
        try await eventually { store.query == "lantern" && store.settled }
        XCTAssertTrue(offerIsVisible)
        store.answerLoginOffer(.notNow)
        XCTAssertFalse(offerIsVisible)

        try await openRealPicker()
        XCTAssertFalse(offerIsVisible)
        XCTAssertFalse(LoginOffer(loginItem: item, defaults: defaults).refreshAvailability())
        XCTAssertEqual(writes, 4)
    }

    @MainActor
    private func recordPaste(in offer: LoginOffer) {
        offer.recordCitationDelivery(IbisPasted, copyOnly: false, shown: IbisPasted, decision: IbisPasted)
    }

    @MainActor
    private func withOffer(_ check: (LoginOffer, UserDefaults, LoginItem) -> Void) throws {
        let suite = "IbisNativeTests.LoginOffer.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let item = LoginItem(readStatus: { .notRegistered }, register: {}, unregister: {})
        check(LoginOffer(loginItem: item, defaults: defaults), defaults, item)
    }
}
