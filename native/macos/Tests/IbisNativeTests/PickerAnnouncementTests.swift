import XCTest
@testable import IbisNative

final class PickerAnnouncementTests: XCTestCase {
    private let lantern = PickerAnnouncementTests.row("Lanterns at North Quay")
    private let bridge = PickerAnnouncementTests.row("Bridges and Their Shadows")

    @MainActor
    func testOpenFollowedByNoticeRetainsTheInitialResults() {
        let announcer = PickerAnnouncer()
        var spoken: [String] = []
        func post(_ speech: PickerAnnouncement) {
            if let text = speech.text(query: "", isKey: true) { spoken.append(text) }
        }
        let opened = state(highlight: lantern, count: "2 results")
        announcer.update(from: nil, to: opened, post: post)
        XCTAssertTrue(spoken.isEmpty)

        let noticed = state(highlight: lantern, notice: notice("Copy the citation"), count: "2 results")
        announcer.update(from: opened, to: noticed, post: post)
        XCTAssertEqual(spoken, ["Copy the citation\n2 results\nLanterns at North Quay, Mira Vale"])
    }

    func testNoticeRetainsTheCountWaitingForAQueryToSettle() throws {
        let before = state(highlight: lantern)
        let typed = state(highlight: lantern, query: "lantern", count: "1 result")
        let waiting = try XCTUnwrap(PickerAnnouncement.between(before, typed))
        let noticed = state(highlight: lantern, notice: notice("Copy the citation"), query: "lantern", count: "1 result")
        let replacement = try XCTUnwrap(PickerAnnouncement.between(typed, noticed, pending: waiting))

        XCTAssertEqual(replacement.count, waiting.count)
        XCTAssertEqual(replacement.delay, .zero)
    }

    func testInitialStateReadsResultsAndDoesNotDescribeResumedReferencesAsNew() throws {
        let initial = state(highlight: lantern, entries: [entry(bridge)], count: "2 results")
        let announcement = try XCTUnwrap(PickerAnnouncement.between(nil, initial))

        XCTAssertEqual(announcement.text(query: "", isKey: true), "2 results\nLanterns at North Quay, Mira Vale")
        XCTAssertEqual(announcement.delay, .milliseconds(500))
        XCTAssertNil(PickerAnnouncement.between(nil, state()))
    }

    func testSelectionMovesWithoutRepeatingCountOrNotice() throws {
        let copyNotice = notice("Copy the citation")
        let before = state(highlight: lantern, notice: copyNotice, count: "2 results")
        let after = state(highlight: bridge, entries: [entry(bridge, note: "p. 4")], notice: copyNotice, count: "2 results")
        let announcement = try XCTUnwrap(PickerAnnouncement.between(before, after))

        XCTAssertEqual(announcement.selection, "Bridges and Their Shadows, Mira Vale")
        XCTAssertNil(announcement.notice)
        XCTAssertNil(announcement.count)
        XCTAssertEqual(announcement.delay, .milliseconds(120))
    }

    @MainActor
    func testRapidMovesOnlyPostTheLatestSelection() async throws {
        let announcer = PickerAnnouncer()
        var spoken: [String] = []
        func post(_ speech: PickerAnnouncement) {
            if let text = speech.text(query: "", isKey: true) { spoken.append(text) }
        }
        let first = state(highlight: lantern)
        let second = state(highlight: bridge)
        announcer.update(from: first, to: second, after: .move(step: 1), post: post)
        announcer.update(from: second, to: first, after: .move(step: -1), post: post)
        XCTAssertTrue(spoken.isEmpty)
        try await eventually { !spoken.isEmpty }
        XCTAssertEqual(spoken, ["Lanterns at North Quay, Mira Vale"])
    }

    @MainActor
    func testCancellationPreventsOldResultsFromJoiningANewNotice() {
        let announcer = PickerAnnouncer()
        var spoken: [String] = []
        func post(_ speech: PickerAnnouncement) {
            if let text = speech.text(query: "", isKey: true) { spoken.append(text) }
        }
        let opened = state(highlight: lantern, count: "2 results")
        announcer.update(from: nil, to: opened, post: post)
        announcer.cancel()

        let noticed = state(highlight: lantern, notice: notice("Copy the citation"), count: "2 results")
        announcer.update(from: opened, to: noticed, post: post)
        XCTAssertEqual(spoken, ["Copy the citation"])
    }

    func testLateResultsDoNotSpeakOverNewInputOrAfterTheWindowLosesFocus() throws {
        let before = state(highlight: lantern)
        let late = state(highlight: bridge, query: "bridge", count: "1 result")
        let announcement = try XCTUnwrap(PickerAnnouncement.between(before, late))
        XCTAssertNil(announcement.text(query: "bridges", isKey: true))
        XCTAssertNil(announcement.text(query: "bridge", isKey: false))

        let noticed = state(highlight: bridge, notice: notice("Copy the citation"), query: "bridge", count: "1 result")
        let replacement = try XCTUnwrap(PickerAnnouncement.between(late, noticed, pending: announcement))
        XCTAssertEqual(replacement.text(query: "bridges", isKey: true), "Copy the citation")
    }

    func testNewEmptyResultsClearPendingSelectionAndCount() throws {
        let opened = state(highlight: lantern, count: "2 results")
        let pending = try XCTUnwrap(PickerAnnouncement.between(nil, opened))
        XCTAssertNil(PickerAnnouncement.between(opened, state(query: "missing"), pending: pending))
    }

    func testSearchCountAndSelectionWaitTogether() throws {
        let before = state(highlight: lantern, query: "lantern", count: "1 result")
        let after = state(highlight: bridge, query: "bridge", count: "1 result")
        let announcement = try XCTUnwrap(PickerAnnouncement.between(before, after))

        XCTAssertEqual(announcement.count, "1 result")
        XCTAssertEqual(announcement.selection, "Bridges and Their Shadows, Mira Vale")
        XCTAssertEqual(announcement.delay, .milliseconds(500))
    }

    func testUsesMembershipToSpeakAddingAndRemovingAnEntry() throws {
        let before = state(highlight: lantern, entries: [entry(lantern, added: false)], query: "lantern", count: "1 result")
        let added = state(highlight: bridge, entries: [entry(lantern)], count: "2 results", canUndo: true)
        let pending = try XCTUnwrap(PickerAnnouncement.between(nil, before))
        let addition = try XCTUnwrap(PickerAnnouncement.between(before, added, after: .add, pending: pending))
        XCTAssertEqual(addition.citation, ["Lanterns at North Quay, \(PickerWords.text(.cited))"])
        XCTAssertNil(addition.count)
        XCTAssertNil(addition.selection)
        XCTAssertEqual(addition.delay, .zero)

        let removal = try XCTUnwrap(PickerAnnouncement.between(added, before, after: .remove(item: lantern.id, occurrence: nil)))
        XCTAssertEqual(removal.citation, [PickerWords.text(.removedToken, "Lanterns at North Quay")])
    }

    func testRemovalNoticeNamesReferenceOnceAndUndoSpeaksTheRestoredEntry() throws {
        let before = state(highlight: lantern, entries: [entry(lantern)])
        let removalNotice = notice("Removed Lanterns at North Quay", kind: .removal)
        let removed = state(highlight: lantern, notice: removalNotice, canUndo: true)
        let removal = try XCTUnwrap(PickerAnnouncement.between(before, removed, after: .remove(item: lantern.id, occurrence: nil)))
        XCTAssertTrue(removal.citation.isEmpty)
        XCTAssertEqual(removal.notice, removalNotice.text)

        let undo = try XCTUnwrap(PickerAnnouncement.between(removed, before, after: .undo))
        XCTAssertEqual(undo.citation, ["Lanterns at North Quay, \(PickerWords.text(.cited))"])
        XCTAssertNil(undo.notice)
        XCTAssertEqual(undo.delay, .zero)
    }

    func testUnchangedSpeechCanSurviveANewRevisionOrNoticeOpening() {
        let before = state(highlight: lantern, entries: [entry(lantern, note: "p. 1")],
                           notice: notice("Copy the citation"), canUndo: true)
        let after = state(highlight: lantern, entries: [entry(lantern, note: "p. 2")],
                          notice: notice("Copy the citation", opening: 2), canUndo: true, revision: 2)

        XCTAssertNil(PickerAnnouncement.between(before, after, after: .move(step: 1)))
    }

    func testStartOverReadsTheClearedReferencesAndUnavailableUndoStaysQuiet() throws {
        let before = state(highlight: lantern, entries: [entry(lantern), entry(bridge, added: false)], canUndo: true)
        let cleared = state(highlight: lantern)

        let startOver = try XCTUnwrap(PickerAnnouncement.between(before, cleared, after: .startOver))
        XCTAssertEqual(startOver.citation, [PickerWords.text(.removedToken, "Lanterns at North Quay"),
                                            PickerWords.text(.removedToken, "Bridges and Their Shadows")])
        XCTAssertNil(PickerAnnouncement.between(before, cleared))
        XCTAssertNil(PickerAnnouncement.between(cleared, cleared, after: .undo))
    }

    func testNewNoticeSpeaksWithoutWaitingForSearch() throws {
        let before = state(highlight: lantern)
        let after = state(highlight: lantern, notice: notice("Copy the citation"), query: "lantern", count: "1 result")
        let announcement = try XCTUnwrap(PickerAnnouncement.between(before, after))

        XCTAssertEqual(announcement.notice, "Copy the citation")
        XCTAssertEqual(announcement.count, "1 result")
        XCTAssertEqual(announcement.delay, .zero)
    }

    private func state(highlight: PickerRow? = nil, entries: [PickerEntry] = [], notice: PickerNotice? = nil,
                       query: String = "", count: String? = nil, canUndo: Bool = false, revision: UInt64 = 1) -> PickerState {
        PickerState(addedLabel: nil, canKeepOrder: false, canRedo: false, canUndo: canUndo, citation: entries, citationDecided: true, countLabel: count, deliver: false, effect: nil, format: nil,
                    formatHeld: false, formatScope: nil, forms: [], highlight: highlight?.id, keepOrder: false,
                    palette: nil, query: query, readsAs: nil, resumed: nil, revision: revision,
                    screen: PickerScreen(actions: [], addition: nil, chosenLabel: nil, copyShortTitle: "",
                        deliveryPlan: DeliveryPlan(action: .copy, reason: nil, recovery: nil, shortTitle: "", targetLabel: nil, title: ""),
                        empty: nil, emptySearchHint: nil, enterAction: nil, escapeSteps: [], expanded: true, filters: [],
                        formatAccessibilityLabel: "", formatContext: nil, formatName: "", formatOwner: nil,
                        hasDraft: entries.contains(where: \.added), keepOpen: false,
                        keys: [], noMatchActions: [], notice: notice, peekTarget: highlight?.id, preview: nil, previewPending: nil,
                        referenceList: nil, rememberedFormatOwner: nil, repeatReference: nil,
                        rowMenuTarget: highlight?.id, rowMenus: [], scopeSuggestions: nil, searchPrompt: "",
                        sections: [PickerSection(heading: false, kind: .best, rows: [lantern, bridge], title: nil)],
                        shelf: nil, showActionRow: true, shownPreview: nil, size: .standard, sort: .relevance, sortOptions: [],
                        stayRules: [], tokens: [], typedAdd: nil), status: [],
                    suggestion: nil, suggestionPending: false)
    }

    private func entry(_ row: PickerRow, added: Bool = true, note: String? = nil) -> PickerEntry {
        PickerEntry(added: added, details: .empty, note: note, occurrence: nil, row: row)
    }

    private func notice(_ text: String, kind: PickerNoticeKind = .copy, opening: UInt64 = 1) -> PickerNotice {
        PickerNotice(action: nil, actionLabel: nil, assistantOutput: nil, command: nil, dismissible: false,
                     id: 1, kind: kind, opening: opening, placement: .preview, prompt: nil,
                     remainingMs: nil, status: nil, text: text)
    }

    private static func row(_ title: String) -> PickerRow {
        PickerRow(authorCount: 2, authors: ["Mira Vale", "Tavi Fen"], bylines: ["Vale and Fen"],
                  citationKey: "invented-key", cite: "Vale & Fen 2024", command: nil,
                  dateText: "2024", firstAuthor: "Vale", flag: nil, fullByline: "Vale", id: ItemRef(key: title, library: "invented"),
                  itemType: nil, journal: nil, kind: .article, kindLabel: "Article", matchReasons: ["Title match"],
                  title: title, year: "2024")
    }
}
