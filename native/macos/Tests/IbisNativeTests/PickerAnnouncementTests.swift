import XCTest
@testable import IbisNative

final class PickerAnnouncementTests: XCTestCase {
    private let opened = PickerAnnouncement(citation: [], hint: nil, notice: nil, results:
        PickerResultAnnouncement(count: "2 results", delayMs: 40, keepCount: false, selection: "Lanterns"))
    private let moved = PickerAnnouncement(citation: [], hint: nil, notice: nil, results:
        PickerResultAnnouncement(count: nil, delayMs: 5, keepCount: true, selection: "Bridges"))
    private let notice = PickerAnnouncement(citation: [], hint: nil, notice: "Copied", results: nil)

    @MainActor
    func testNoticeFlushesPendingResultsAcrossAnUnchangedReply() {
        let announcer = PickerAnnouncer()
        announcer.update(opened, query: "") { _ in XCTFail("Posted before delay") }
        announcer.update(nil, query: "") { _ in XCTFail("Posted unchanged state") }
        var spoken: String?
        announcer.update(notice, query: "") { spoken = $0.text(query: "", isKey: true) }
        XCTAssertEqual(spoken, "Copied\n2 results\nLanterns")
    }

    @MainActor
    func testLateResultsDoNotBorrowTheNewQueryOrSwallowANotice() {
        let announcer = PickerAnnouncer()
        let reply = PickerAnnouncement(citation: [], hint: nil, notice: "Copied", results: opened.results)
        var spoken: [String] = []
        func post(_ speech: PickerSpeech) {
            if let text = speech.text(query: "bridge", isKey: true) { spoken.append(text) }
        }
        announcer.update(opened, query: "bridge", fieldIsCurrent: false, post: post)
        announcer.update(notice, query: "bridge", post: post)
        announcer.update(reply, query: "bridge", fieldIsCurrent: false, post: post)
        XCTAssertEqual(spoken, ["Copied", "Copied"])
    }

    @MainActor
    func testRapidMovesKeepPendingCountAndDelayWithLatestSelection() async throws {
        let announcer = PickerAnnouncer()
        var spoken: [PickerSpeech] = []
        announcer.update(opened, query: "") { spoken.append($0) }
        announcer.update(moved, query: "") { spoken.append($0) }
        XCTAssertTrue(spoken.isEmpty)
        try await eventually { !spoken.isEmpty }
        XCTAssertEqual(spoken.map(\.delay), [.milliseconds(40)])
        XCTAssertEqual(spoken.first?.text(query: "", isKey: true), "2 results\nBridges")
    }

    @MainActor
    func testEmptyResultsAndCancellationBothClearPendingSpeech() {
        let announcer = PickerAnnouncer()
        let empty = PickerAnnouncement(citation: [], hint: nil, notice: nil, results:
            PickerResultAnnouncement(count: nil, delayMs: 0, keepCount: false, selection: nil))
        var spoken: [String] = []
        func post(_ speech: PickerSpeech) {
            if let text = speech.text(query: "", isKey: true) { spoken.append(text) }
        }
        announcer.update(opened, query: "", post: post)
        announcer.update(empty, query: "", post: post)
        announcer.update(notice, query: "", post: post)
        announcer.update(opened, query: "", post: post)
        announcer.cancel()
        announcer.update(notice, query: "", post: post)
        XCTAssertEqual(spoken, ["Copied", "Copied"])
    }

    @MainActor
    func testDelayedSelectionChecksCurrentInputAndFocus() async throws {
        let announcer = PickerAnnouncer()
        var posted: PickerSpeech?
        announcer.update(moved, query: "bridge") { posted = $0 }
        try await eventually { posted != nil }
        let speech = try XCTUnwrap(posted)
        XCTAssertEqual(speech.delay, .milliseconds(5))
        XCTAssertNil(speech.text(query: "bridges", isKey: true))
        XCTAssertNil(speech.text(query: "bridge", isKey: false))
    }
}
