import CIbisNative
import XCTest
@testable import IbisNative

final class PickerNoticeTests: XCTestCase {
    @MainActor
    func testShownOfferSkipsNextOpeningAndAcceptedActionSurvivesDismissal() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.pinnedDestination = ("Invented Writer", nil, IbisPasted)
        store.offerNotices([.openAtLogin])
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
