import XCTest
@testable import IbisNative

final class PickerAnnouncementTests: XCTestCase {
    private let lantern = PickerAnnouncementTests.row("Lanterns at North Quay")
    private let bridge = PickerAnnouncementTests.row("Bridges and Their Shadows")

    func testSelectionMovesWithoutRepeatingCountOrNotice() throws {
        let copyNotice = notice("Copy the citation")
        let before = state(highlight: lantern, notice: copyNotice, count: "2 results")
        let after = state(highlight: bridge, entries: [entry(bridge, note: "p. 4")], notice: copyNotice, count: "2 results")
        let announcement = try XCTUnwrap(PickerAnnouncement.between(before, after))

        XCTAssertEqual(announcement.selection, .init(row: bridge, added: true, note: "p. 4"))
        XCTAssertNil(announcement.notice)
        XCTAssertNil(announcement.count)
        XCTAssertFalse(announcement.waitsForSearch)
    }

    func testSearchCountAndSelectionWaitTogether() throws {
        let before = state(highlight: lantern, query: "lantern", count: "1 result")
        let after = state(highlight: bridge, query: "bridge", count: "1 result")
        let announcement = try XCTUnwrap(PickerAnnouncement.between(before, after))

        XCTAssertEqual(announcement.count, "1 result")
        XCTAssertEqual(announcement.selection?.row, bridge)
        XCTAssertTrue(announcement.waitsForSearch)
    }

    func testUsesMembershipToSpeakAddingAndRemovingAnEntry() throws {
        let before = state(highlight: lantern, entries: [entry(lantern, added: false)])
        let added = state(highlight: lantern, entries: [entry(lantern)], canUndo: true)
        let addition = try XCTUnwrap(PickerAnnouncement.between(before, added, after: .add))
        XCTAssertEqual(addition.citation, ["Lanterns at North Quay, \(PickerWords.text(.cited))"])
        XCTAssertNil(addition.selection)
        XCTAssertFalse(addition.waitsForSearch)

        let removal = try XCTUnwrap(PickerAnnouncement.between(added, before, after: .remove(item: lantern.id)))
        XCTAssertEqual(removal.citation, [PickerWords.text(.removedToken, "Lanterns at North Quay")])
    }

    func testRemovalNoticeNamesReferenceOnceAndUndoSpeaksTheRestoredEntry() throws {
        let before = state(highlight: lantern, entries: [entry(lantern)])
        let removalNotice = notice("Removed Lanterns at North Quay", kind: .removal)
        let removed = state(highlight: lantern, notice: removalNotice, canUndo: true)
        let removal = try XCTUnwrap(PickerAnnouncement.between(before, removed, after: .remove(item: lantern.id)))
        XCTAssertTrue(removal.citation.isEmpty)
        XCTAssertEqual(removal.notice, removalNotice.text)

        let undo = try XCTUnwrap(PickerAnnouncement.between(removed, before, after: .undo))
        XCTAssertEqual(undo.citation, [PickerWords.text(.undo), "Lanterns at North Quay, \(PickerWords.text(.cited))"])
        XCTAssertNil(undo.notice)
        XCTAssertFalse(undo.waitsForSearch)
    }

    func testUnchangedSpeechCanSurviveANewRevisionOrNoticeOpening() {
        let before = state(highlight: lantern, entries: [entry(lantern, note: "p. 1")],
                           notice: notice("Copy the citation"), canUndo: true)
        let after = state(highlight: lantern, entries: [entry(lantern, note: "p. 2")],
                          notice: notice("Copy the citation", opening: 2), canUndo: true, revision: 2)

        XCTAssertNil(PickerAnnouncement.between(before, after, after: .move(step: 1)))
    }

    func testClearingTheDraftAndUnavailableUndoStayQuiet() {
        let before = state(highlight: lantern, entries: [entry(lantern)], canUndo: true)
        let cleared = state(highlight: lantern)

        XCTAssertNil(PickerAnnouncement.between(before, cleared, after: .startOver))
        XCTAssertNil(PickerAnnouncement.between(before, cleared))
        XCTAssertNil(PickerAnnouncement.between(cleared, cleared, after: .undo))
    }

    func testNewNoticeSpeaksWithoutWaitingForSearch() throws {
        let before = state(highlight: lantern)
        let after = state(highlight: lantern, notice: notice("Copy the citation"), query: "lantern", count: "1 result")
        let announcement = try XCTUnwrap(PickerAnnouncement.between(before, after))

        XCTAssertEqual(announcement.notice, "Copy the citation")
        XCTAssertEqual(announcement.count, "1 result")
        XCTAssertFalse(announcement.waitsForSearch)
    }

    private func state(highlight: PickerRow? = nil, entries: [PickerEntry] = [], notice: PickerNotice? = nil,
                       query: String = "", count: String? = nil, canUndo: Bool = false, revision: UInt64 = 1) -> PickerState {
        PickerState(canKeepOrder: false, canUndo: canUndo, citation: entries, countLabel: count, format: nil,
                    formatHeld: false, formatScope: nil, forms: [], highlight: highlight?.id, keepOrder: false,
                    notice: notice, preview: nil, query: query, readsAs: nil, resumed: nil, revision: revision,
                    sections: [PickerSection(kind: .best, rows: [lantern, bridge])], status: [])
    }

    private func entry(_ row: PickerRow, added: Bool = true, note: String? = nil) -> PickerEntry {
        PickerEntry(added: added, details: .empty, note: note, row: row)
    }

    private func notice(_ text: String, kind: PickerNoticeKind = .copy, opening: UInt64 = 1) -> PickerNotice {
        PickerNotice(action: nil, dismissible: false, kind: kind, opening: opening, prompt: nil, status: nil, text: text)
    }

    private static func row(_ title: String) -> PickerRow {
        PickerRow(authorCount: 1, authors: ["Mira Vale"], bylines: ["Vale"], citationKey: nil, cite: "Vale 2024",
                  dateText: "2024", firstAuthor: "Vale", fullByline: "Vale", id: ItemRef(key: title, library: "invented"),
                  itemType: nil, journal: nil, kind: .article, kindLabel: "Article", matchReasons: [],
                  title: title, year: "2024")
    }
}
