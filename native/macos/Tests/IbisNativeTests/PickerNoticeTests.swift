import CIbisNative
import XCTest
@testable import IbisNative

final class PickerNoticeTests: XCTestCase {
    @MainActor
    func testOptionReturnDeliversBeforeShownReplyAndIgnoresItsDisconnect() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        var grants: [Bool] = []
        var reply: CheckedContinuation<Void, Never>?
        let store = PickerStore(engine: fixture.client(), file: fixture.library, nativeWriteCitation: { _, grant in
            grants.append(grant.paste)
            return 1
        }, acknowledgeNoticeShown: { _ in
            await withCheckedContinuation { reply = $0 }
            throw DaemonError.changed
        }, nativePasteDecision: { _, _, _ in IbisPasted })
        defer {
            reply?.resume()
            store.dismiss()
        }

        store.offerNotices([.openAtLogin], completedDeliveries: 3)
        store.present(app: "com.example.invented-writer", name: "Invented Writer", pid: 42)
        try await eventually { store.libraryReady && store.settled }
        store.type("lantern")
        try await eventually { store.settled && store.canDeliver }
        let notice = try XCTUnwrap(store.engineNotice)
        XCTAssertEqual(notice.prompt, .openAtLogin)
        XCTAssertEqual(store.deliveryTitle, PickerWords.text(.paste, "Invented Writer"))

        store.noticeShown(notice)
        store.setOptionHeld(true)
        XCTAssertEqual(store.deliveryTitle, PickerWords.text(.copyCitation))
        store.deliver(copyOnly: store.optionHeld)
        XCTAssertTrue(store.isDelivering)
        XCTAssertFalse(store.returnPending)

        try await eventually { grants == [false] && reply != nil && !store.isDelivering }
        let pending = try XCTUnwrap(reply)
        reply = nil
        pending.resume()
        await store.dismissal?.value
        XCTAssertNil(store.clientProblem)
        XCTAssertFalse(store.returnPending)
        XCTAssertEqual(grants, [false])
    }

    @MainActor
    func testShownOfferSkipsNextOpeningAndAcceptedActionSurvivesDismissal() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.pinnedDestination = ("Invented Writer", nil, IbisPasted)
        store.offerNotices([.openAtLogin], completedDeliveries: 3)
        var accepted: [NoticePrompt] = []
        store.performNoticeOffer = { accepted.append($0) }
        defer { store.dismiss() }

        func open() async throws {
            store.present(app: "com.example.invented-writer")
            try await eventually { store.libraryReady && store.settled }
        }

        try await open()
        let first = try XCTUnwrap(store.engineNotice)
        XCTAssertEqual(first.prompt, .openAtLogin)
        store.noticeShown(first)
        try await eventually { store.settled }
        store.dismiss()

        try await open()
        XCTAssertNil(store.engineNotice?.prompt)
        store.dismiss()

        try await open()
        let next = try XCTUnwrap(store.engineNotice)
        XCTAssertEqual(next.prompt, .openAtLogin)
        store.actOnNotice(next)
        store.dismiss()
        try await eventually { accepted == [.openAtLogin] }

        try await open()
        XCTAssertNil(store.engineNotice?.prompt)
        XCTAssertEqual(accepted, [.openAtLogin])
    }
}
