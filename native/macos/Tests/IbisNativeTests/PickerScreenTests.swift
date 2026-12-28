import CIbisNative
import Foundation
import XCTest
@testable import IbisNative

final class PickerScreenTests: XCTestCase {
    @MainActor
    func testReferenceListReopensAndCopiesThroughTheCheckedDelivery() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        var runs: [String?] = []
        var grants: [PickerDeliverResult] = []
        let store = PickerStore(engine: engine, file: fixture.library, openPicker: { request in
            runs.append(request.appRun)
            return try await engine.open(request)
        }, writeCitation: { grant in
            grants.append(grant)
            return 1
        }, nativePasteDecision: { _, _ in .copied(reason: .copyOnly) })
        defer { store.dismiss() }

        func openWriter() async throws {
            store.present(app: "org.example.inventedwriter", name: "Invented Writer", pid: 42)
            try await eventually { store.settled && store.libraryReady }
            store.useFormatOnce("apa")
            try await eventually { store.settled && store.state?.format == "apa" }
        }
        try await openWriter()
        XCTAssertNil(store.action(.referenceList))
        for query in ["lanterns", "bridges"] {
            let before = grants.count
            store.type(query)
            try await eventually { store.settled && store.canRun(.deliver) }
            store.deliver()
            try await eventually { grants.count == before + 1 && !store.isDelivering }
            store.dismiss()
            try await openWriter()
        }
        XCTAssertNotNil(runs.first ?? nil)
        XCTAssertEqual(Set(runs).count, 1)
        XCTAssertEqual(store.screen?.referenceList?.detail, "The 2 references you cited in \u{2068}Invented Writer\u{2069} since Ibis opened")
        XCTAssertEqual(store.title(.referenceList), "Copy Reference List")
        XCTAssertTrue(store.run(.referenceList))
        try await eventually { grants.count == 3 && !store.isDelivering }
        let list = try XCTUnwrap(grants.last)
        XCTAssertEqual(list.plan.action, .copy)
        XCTAssertEqual(list.text.components(separatedBy: "\n").map { String($0.prefix(4)) }, ["Fen,", "Vale"])
        XCTAssertNotNil(list.rtf)
    }

    @MainActor
    func testFormatModeUsesItsOwnSearchAndAppliesOneFormat() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.present(app: nil)
        defer { store.dismiss() }
        try await eventually { store.settled && store.libraryReady }
        store.type("north")
        try await eventually { store.settled && store.screen?.preview != nil }
        let reference = try XCTUnwrap(store.highlight)

        store.openFormatMenu()
        let mode = try XCTUnwrap(store.formatMode)
        store.searchInput("chicago")
        await mode.load(try XCTUnwrap(mode.read))
        await mode.render(try XCTUnwrap(mode.choice))
        XCTAssertNotNil(mode.preview?.citation)
        XCTAssertNotNil(mode.preview?.entry)
        let format = try XCTUnwrap(mode.selection)
        mode.accept()

        try await eventually { store.settled && store.state?.format == format }
        XCTAssertNil(store.formatMode)
        XCTAssertEqual(store.query, "north")
        XCTAssertEqual(store.highlight, reference)
        XCTAssertEqual(store.state?.formatHeld, true)
    }

    @MainActor
    func testAnOldHeadingKeepsNewlyTypedWords() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.present(app: nil)
        defer { store.dismiss() }
        try await eventually { store.settled && store.libraryReady }
        store.type("north zzqxv")
        try await eventually { store.settled && store.resultSections.contains { $0.word == "north" } }
        store.type("north zzqxv bridges")
        store.chooseWord("north")
        XCTAssertEqual(store.query, "north zzqxv bridges")
    }

    @MainActor
    func testCompletingALibraryScopeKeepsTheReferenceWords() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.present(app: nil)
        defer { store.dismiss() }
        try await eventually { store.settled && store.libraryReady }
        store.type("north lib:")
        try await eventually { store.settled && !store.scopeSuggestions.isEmpty }
        let completion = try XCTUnwrap(store.scopeSuggestions.first)
        XCTAssertTrue(completion.query.hasPrefix("north lib:"))
        XCTAssertTrue(store.canHoldFocus(.completeScope(completion.query), focused: nil))
        store.completeScope(completion.query)
        try await eventually { store.settled && !store.rows.isEmpty }
        XCTAssertEqual(store.query, completion.query)
        XCTAssertTrue(store.scopeSuggestions.isEmpty)
        XCTAssertFalse(store.canHoldFocus(.completeScope(completion.query), focused: nil))
    }

    @MainActor
    func testCommandsKeepTheReferenceSearchAndRunLocalAndEngineActions() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.present(app: nil)
        defer { store.dismiss() }
        try await eventually { store.libraryReady && store.settled }
        store.type("north")
        try await eventually { store.settled && store.canOpenCitationDetails }

        XCTAssertTrue(store.run(.actions))
        try await eventually { store.inPalette && store.settled }
        store.searchInput("sort date added")
        try await eventually { store.inPalette && store.settled && store.rows.contains { $0.command == .sortDateAdded } }
        let sort = try XCTUnwrap(store.rows.first { $0.command == .sortDateAdded })
        XCTAssertTrue(store.runPalette(row: sort.id))
        try await eventually { store.settled && !store.inPalette && store.screen?.sort == .dateAdded }
        XCTAssertEqual(store.query, "north")

        XCTAssertTrue(store.run(.actions))
        try await eventually { store.inPalette && store.settled }
        store.searchInput("citation details")
        try await eventually { store.settled && store.rows.contains { $0.command == .citationDetails } }
        let details = try XCTUnwrap(store.rows.first { $0.command == .citationDetails })
        XCTAssertEqual(store.key(for: .citationDetails)?.glyph, "⌘I")
        XCTAssertTrue(store.runPalette(row: details.id))
        try await eventually { store.settled && store.citationDetailsOpen }
        XCTAssertEqual(store.query, "north")
        XCTAssertTrue(store.escape())
        XCTAssertTrue(store.run(.actions))
        try await eventually { store.inPalette && store.settled }
        store.searchInput("no such command")
        try await eventually { store.settled && store.rows.isEmpty }
        XCTAssertTrue(store.escape())
        try await eventually { !store.inPalette && store.settled && store.query == "north" }

        // Typed before Commands have opened, a word still looks for a command and is not added to the search.
        XCTAssertTrue(store.run(.actions))
        XCTAssertEqual(store.query, "")
        store.searchInput("citation details")
        XCTAssertTrue(store.run(.actions))
        try await eventually { store.inPalette && store.settled && store.rows.contains { $0.command == .citationDetails } }
        XCTAssertEqual(store.query, "citation details")
        XCTAssertTrue(store.escape())
        try await eventually { !store.inPalette && store.settled && store.query == "north" }

        XCTAssertTrue(store.run(.clearSearch))
        try await eventually { store.settled && store.query.isEmpty && store.state?.query == "" }

        XCTAssertFalse(store.keepOpen)
        XCTAssertTrue(store.run(.keepOpen))
        try await eventually { store.settled && store.keepOpen }
        XCTAssertTrue(store.run(.keepOpen))
        try await eventually { store.settled && !store.keepOpen }
    }

    @MainActor
    func testRenderedPeekFollowsTheSavedSwitchAndQuickRowToggles() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        _ = try await engine.setPreference(.previewPanel, .boolean(true))
        let store = PickerStore(engine: engine, file: fixture.library,
                                nativePasteDecision: { _, _ in .copied(reason: .noTarget) })
        store.present(app: nil)
        defer { store.dismiss() }
        try await eventually { store.settled && store.libraryReady }
        store.type("invented")
        try await eventually { store.settled && store.references.count == 2 && store.renderedPeek?.entry != nil }
        let other = try XCTUnwrap(store.references.first { $0.id != store.peek }?.id)

        store.togglePeek(other)
        store.togglePeek(other)
        try await eventually { store.settled && store.highlight == other }
        XCTAssertNil(store.peek)
        XCTAssertNil(store.renderedPeek)

        store.togglePeek()
        try await eventually { store.peek == other && store.renderedPeek?.entry != nil }
        store.type("invented zzqxv")
        try await eventually { store.settled && store.resultSections.first?.word == "invented" && store.screen?.lookupLine != nil }
        XCTAssertEqual(store.references.count, 2)
        XCTAssertNil(store.peek)
        XCTAssertNil(store.renderedPeek)
        store.move(-1)
        try await eventually { store.settled && store.renderedPeek?.entry != nil }
        XCTAssertEqual(store.peek, store.references.last?.id)
        let saved = try await engine.readSettings()
        XCTAssertTrue(saved.preferences.previewPanel)
    }

    @MainActor
    func testBlankLocatorUsesReferenceTypeUntilTheReaderChoosesAKind() async throws {
        let fixture = try Fixture()
        try Data("""
        [
          {"id":"coastcast","type":"broadcast","title":"Coastcast Forecast"},
          {"id":"quaycode","type":"legislation","title":"Quaycode Access Act"},
          {"id":"brinebook","type":"book","title":"Brinebook Field Notes"}
        ]
        """.utf8).write(to: fixture.library)
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.present(app: nil)
        defer { store.dismiss() }
        try await eventually { store.settled && store.libraryReady }

        for (query, suggested) in [("coastcast", LocatorTerm.timestamp), ("quaycode", .section), ("brinebook", .page)] {
            store.type(query)
            try await eventually { store.settled && store.references.count == 1 && store.highlight != nil }
            let item = try XCTUnwrap(store.citation.first?.target)
            XCTAssertEqual(store.locatorKind(for: item), suggested)
            store.chooseLocatorKind(item, .chapter)
            XCTAssertEqual(store.locatorKind(for: item), .chapter)
        }
    }

    /// Keyboard focus follows the screen model: a control holds focus only while it is drawn and can act.
    @MainActor
    func testFooterControlsHoldFocusOnlyWhileTheScreenOffersThem() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library,
                                nativePasteDecision: { _, _ in .pasteSent })
        store.performNoticeOffer = { _ in }
        store.present(app: fixture.opening.app, name: "Invented Writer", pid: 42)
        defer { store.dismiss() }
        func holding() -> Set<PickerControl> {
            let controls: [PickerControl] = [.format, .citation, .delivery, .lookup, .actions,
                                             .notice(.dismissNotice), .notice(.respondToNotice)]
            return Set(controls.filter { store.canHoldFocus($0, focused: $0) })
        }

        try await eventually { store.settled && store.libraryReady }
        store.type("lantern")
        try await eventually { store.settled && store.canRun(.deliver) }
        XCTAssertEqual(holding(), [.format, .citation, .delivery, .actions])

        store.type("zzznevermatched")
        XCTAssertTrue(store.citationShelfPending)
        XCTAssertTrue(store.showsCitationShelf, "The painted citation stays in place while search is in flight.")
        XCTAssertFalse(store.canOpenCitationDetails)
        try await eventually { store.settled && !store.canRun(.deliver) }
        XCTAssertFalse(store.showsCitationShelf, "An undrafted citation leaves when no matches are confirmed.")
        XCTAssertEqual(holding(), [.format, .actions, .lookup], "Look Online takes the main button’s place.")

        store.type("lantern")
        try await eventually { store.settled && store.canRun(.deliver) }
        store.add()
        store.type("bridges")
        try await eventually { store.settled && store.highlight != nil && store.added.count == 1 }
        store.add()
        try await eventually { store.settled && store.added.count == 2 && store.query.isEmpty }
        XCTAssertFalse(store.sections.contains { $0.kind == .chosen }, "Chosen references stay in the citation card, not a list.")
        XCTAssertTrue(holding().isSuperset(of: [.citation, .delivery]))
        store.type("zzznevermatched")
        try await eventually { store.settled && store.screen?.empty?.kind == .noMatches }
        XCTAssertTrue(holding().contains(.citation))
        XCTAssertNotNil(store.screen?.preview, "A retained draft still shows its formatted citation at no matches.")
        XCTAssertEqual(store.citation.filter(\.added).count, 2)

        // A staged update shows beside a draft; a setting offer would wait for the empty picker.
        store.offerNotices([.restartToUpdate], completedDeliveries: 3)
        store.type("")
        try await eventually { store.settled && store.engineNotice?.prompt == .restartToUpdate }
        let notice = try XCTUnwrap(store.engineNotice)
        XCTAssertTrue(holding().isSuperset(of: Set(store.noticeCommands.map(PickerControl.notice))))
        store.dismissNotice(notice)
        try await eventually { store.settled && store.engineNotice?.prompt != .restartToUpdate }
        XCTAssertTrue(holding().isDisjoint(with: [.notice(.dismissNotice), .notice(.respondToNotice)]))
    }

    /// A large library's first read outlasts a turn: the picker shows its
    /// loading card, keeps what is typed, and shows results once it is read,
    /// never a failure.
    @MainActor
    func testALibraryStillLoadingShowsItsCardAndThenResultsWithoutAFailure() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let gate = AsyncStream<Void>.makeStream()
        let store = PickerStore(engine: engine, file: fixture.library, libraryChange: { revision in
            var held = gate.stream.makeAsyncIterator()
            _ = await held.next()
            return try await engine.libraryChange(revision: revision)
        })
        defer { store.dismiss() }
        store.present(app: nil)

        try await eventually { store.libraryLoading && !store.isOpening }
        XCTAssertFalse(store.libraryReady)
        XCTAssertNil(store.clientProblem)
        XCTAssertTrue(store.searchVisible)
        store.type("north")
        gate.continuation.yield()

        try await eventually { store.libraryReady && store.settled && !store.rows.isEmpty }
        XCTAssertFalse(store.libraryLoading)
        XCTAssertNil(store.clientProblem)
        XCTAssertEqual(store.query, "north")
    }
}
