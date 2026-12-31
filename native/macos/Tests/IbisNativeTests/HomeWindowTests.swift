import AppKit
import Carbon
import CIbisNative
import Combine
import XCTest
@testable import IbisNative

final class HomeWindowTests: XCTestCase {
    func testLibraryToolbarLabelsAreInTheGeneratedCatalogue() {
        for key in ["home-local-filter", "home-local-sort", "home-local-cite", "home-export-references", "session-copy"] {
            XCTAssertNotEqual(SettingsDeclaration.text(key, in: .enUS), key)
        }
    }

    @MainActor
    func testSettingsReviewFollowsWaitingAdditionsAndIgnoresStalePresses() async throws {
        let fixture = try Fixture()
        var opened = 0
        let additions = AiAdditions(engine: fixture.client()) { opened += 1 }
        defer { additions.stop() }
        func show(_ count: UInt64) {
            let requests = (0..<count).map { index in
                let id = "waiting-\(index)"
                return AiAdditionConfirmation(
                    choices: [AiReviewChoice(decision: .dontAdd(id: id), label: "Decline"),
                              AiReviewChoice(decision: .add(id: id), label: "Add")],
                    explanation: "Invented book \(index)", id: id, title: "Invented app"
                )
            }
            let state = AiAdditionState(authorizeZotero: false, confirmations: requests,
                                        count: count, keepAll: nil, label: "Invented count \(count)", next: nil,
                                        previous: nil, receipt: nil, unreviewed: [], zoteroStatus: nil)
            additions.changed(state)
            XCTAssertEqual(additions.state?.label, state.label)
            XCTAssertEqual(additions.state?.confirmations, requests)
        }
        show(2)
        show(1)
        additions.showReview()
        XCTAssertEqual(opened, 1)
        show(0)
        additions.showReview()
        show(1)
        additions.changed(nil)
        XCTAssertNil(additions.state)
        additions.showReview()
        XCTAssertEqual(opened, 1)
    }

    @MainActor
    func testOpeningTheWindowLoadsSectionsAndFollowsTheirToolbarTitles() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = HomeStore(engine: fixture.client(), libraryFile: fixture.library, openPicker: {},
                              useLibrary: { _ in }, dropPDF: { _ in })
        let additions = AiAdditions(engine: fixture.client(), openReview: { store.show(.addedByAi) })
        let controller = HomeWindow(store: store, additions: additions, closed: {})
        controller.showWindow(nil)
        defer { controller.close() }
        try await eventually { store.model != nil }
        let window = try XCTUnwrap(controller.window)
        XCTAssertGreaterThanOrEqual(window.frame.width, 720)
        XCTAssertGreaterThanOrEqual(window.frame.height, 480)
        window.setContentSize(NSSize(width: 900, height: 600))
        try await eventually {
            store.librarySearch != nil && store.library != nil && !store.libraryLoading &&
                store.overview?.kind.isEmpty == false && window.title == store.overview?.name
        }
        let toolbar = try XCTUnwrap(window.toolbar)
        let visible = try XCTUnwrap(toolbar.visibleItems)
        // Only the report's Back button and a collapsed sidebar divider may be hidden.
        let hidden = toolbar.items.filter { !visible.contains($0) && !($0 is NSTrackingSeparatorToolbarItem) }
        XCTAssertEqual(hidden.map(\.itemIdentifier.rawValue), ["ibis.check-back"])
        XCTAssertGreaterThanOrEqual(try XCTUnwrap(store.librarySearch).frame.width, 110)
        // AppKit can rebuild the bridged toolbar or move an item into overflow.
        // Read the window's current item settings independently of that layout.
        func shownIDs() -> Set<String> {
            Set((window.toolbar?.items ?? [])
                .filter { !$0.isHidden }
                .map(\.itemIdentifier.rawValue)
                .filter { $0.hasPrefix("ibis.") })
        }
        func toolbarState() -> String {
            let visible = window.toolbar?.visibleItems?.map(\.itemIdentifier.rawValue) ?? []
            return "\(window.title), shown: \(shownIDs().sorted()), visible: \(visible)"
        }
        let browsing = shownIDs()
        XCTAssertTrue(browsing.contains("ibis.filter"))
        XCTAssertFalse(browsing.contains("ibis.check-back"))
        store.showLibraryCheck()
        try await eventually(details: "Check Library should show only Back in its app toolbar.",
                             observed: toolbarState()) {
            window.title == SettingsDeclaration.text("home-check-library") && shownIDs() == ["ibis.check-back"]
        }
        store.leaveLibraryCheck(restoreFocus: true)
        try await eventually(details: "Back should restore the Library toolbar and search.",
                             observed: toolbarState()) {
            window.title == store.overview?.name && shownIDs() == browsing && store.librarySearch != nil
        }
        let sections = try XCTUnwrap(store.model?.sections)
        XCTAssertEqual(sections.first?.section, .library)
        let library = try XCTUnwrap(store.overview?.name)
        XCTAssertFalse(library.isEmpty)
        XCTAssertEqual(sections.map(\.section), [.library, .thisDocument])
        let reference = try XCTUnwrap(store.libraryRows.first?.item)
        // What an AI app added is a list of the Library, not a page.
        store.show(.addedByAi)
        try await eventually { store.library?.query.list == .addedByAi && !store.libraryLoading }
        XCTAssertTrue(store.libraryRows.isEmpty)
        // Share opens its sheet with the chosen references, never an empty page.
        store.share([reference])
        try await eventually { !store.busy && store.card != nil }
        XCTAssertEqual(window.title, library)
    }

    @MainActor
    func testLibraryKeepsSelectionThroughRefreshAndDocumentSwitch() async throws {
        let fixture = try Fixture()
        _ = try fixture.identifyDaemon()
        let shelf = try fixture.shelf()
        let store = HomeStore(engine: fixture.client(), libraryFile: shelf, openPicker: {},
                              useLibrary: { _ in }, dropPDF: { _ in },
                              noteRecentDocument: { _ in })
        defer { store.close() }
        await store.load()
        try await eventually { store.library != nil }

        let title = "Invented marsh clocks"
        let blank = try await store.recordForm(draft: nil)
        store.changeLibrary(.save(draft: RecordDraft(itemType: blank.itemType,
            people: [RecordPerson(name: .person(family: "Fen", given: "Rin"), role: .author)],
            values: [RecordValue(id: "title", value: title), RecordValue(id: "issued", value: "2025")]), library: store.overview?.destination))
        try await eventually { !store.busy && store.library?.selected?.title == title }
        let row = try XCTUnwrap(store.library?.selected)

        store.setLibraryFilter(\.query, to: "marsh")
        try await eventually { store.library?.query.query == "marsh" && !store.libraryLoading }
        store.openReferencePane(row.item)
        try await eventually { store.library?.selected?.item == row.item }
        XCTAssertEqual(store.libraryPane, .reference)
        store.toggleReferencePane()
        XCTAssertNil(store.libraryPane)
        XCTAssertEqual(store.chosen, [row.item])

        let manuscript = fixture.root.appendingPathComponent("Invented marsh.md")
        try Data("An invented note.\n".utf8).write(to: manuscript)
        XCTAssertTrue(store.open(manuscript))
        try await eventually { store.section == .thisDocument && !store.busy }
        XCTAssertEqual(store.sidebarDocuments.first, manuscript)

        store.select(.library)
        store.refresh()
        try await eventually { !store.libraryLoading && store.library?.selected?.item == row.item }
        XCTAssertEqual(store.libraryFilters.query, "marsh")
        XCTAssertEqual(store.librarySelection, row.item)

        // Cited In is a filter under Library. Returning from a document keeps it.
        let filter = HomeLibraryListId.citedIn(place: String(repeating: "a", count: 64))
        store.setLibraryFilter(\.list, to: filter)
        store.select(.thisDocument)
        XCTAssertEqual(store.section, .thisDocument)
        store.visitLibrary(nil)
        XCTAssertEqual(store.libraryFilters.list, filter)
        XCTAssertEqual(store.libraryFilters.query, "marsh")
    }

    func testLibraryAndImportUseTheSameBackThreshold() {
        XCTAssertTrue(MacLayout.needsBack(720 - MacLayout.homeSidebarWidth.lowerBound, large: false))
        XCTAssertFalse(MacLayout.needsBack(900 - MacLayout.homeSidebarWidth.lowerBound, large: false))
        XCTAssertTrue(MacLayout.needsBack(672, large: true))
        XCTAssertFalse(MacLayout.needsBack(1300 - MacLayout.homeSidebarWidth.lowerBound, large: true))
    }

    @MainActor
    func testLibraryFiltersFollowEachChange() async throws {
        let fixture = try Fixture()
        _ = try fixture.identifyDaemon()
        let store = HomeStore(engine: fixture.client(), libraryFile: fixture.library, openPicker: {},
                              useLibrary: { _ in }, dropPDF: { _ in })
        defer { store.close() }
        await store.load()
        try await eventually { store.library != nil }

        store.setLibraryFilter(\.query, to: "Quillfeather")
        store.setLibraryFilter(\.sort, to: .title)
        try await eventually { !store.libraryLoading && store.library?.query.sort == .title }
        XCTAssertEqual(store.library?.query.query, "Quillfeather")
        XCTAssertFalse(store.filterValue.isEmpty)
        XCTAssertEqual(store.libraryRows.count, 0)

        store.clearFilters()
        try await eventually { !store.libraryLoading && !store.libraryRows.isEmpty }
        XCTAssertEqual(store.library?.query.query, "")
        XCTAssertTrue(store.filterValue.isEmpty)

        store.visitLibrary(.addedByAi)
        store.setLibraryFilter(\.query, to: "Quillfeather")
        store.setLibraryFilter(\.query, to: "")
        try await eventually { !store.libraryLoading && store.library?.query.list == .addedByAi }
        XCTAssertTrue(store.libraryRows.isEmpty)
        store.visitLibrary(nil)
        try await eventually { !store.libraryLoading && !store.libraryRows.isEmpty }
        XCTAssertEqual(store.libraryFilters, HomeStore.LibraryFilters())
    }

    @MainActor
    func testDroppedListShowsMergeDetailsOnDemand() async throws {
        let fixture = try Fixture()
        _ = try fixture.identifyDaemon()
        let shelf = try fixture.shelf()
        let store = HomeStore(engine: fixture.client(), libraryFile: shelf, openPicker: {},
                              useLibrary: { _ in }, dropPDF: { _ in })
        defer { store.close() }
        await store.load()
        try await eventually { store.library != nil }
        let file = fixture.root.appendingPathComponent("Invented parcels.bib")
        try (0..<320).map { "@book{p\($0), title = {Invented parcel \($0)}, year = {2025}}\n" }.joined()
            .write(to: file, atomically: true, encoding: .utf8)
        store.select(.library)
        store.drop([file])
        try await eventually { store.card != nil && !store.busy }
        let card = try XCTUnwrap(store.card)
        let papers = card.rows.filter { $0.tick != nil }
        XCTAssertEqual(papers.count, 320)
        let row = try XCTUnwrap(papers.first)
        XCTAssertNil(try XCTUnwrap(row.more).lines)
        store.answer(.open(open: true, row: row.id), revision: card.revision)
        func lines() -> [String]? { store.card?.rows.first { $0.id == row.id }?.more?.lines }
        try await eventually { !store.busy && lines()?.isEmpty == false }
        XCTAssertTrue(lines()?.joined().contains("Invented parcel") == true)
        store.press(.main)
        try await eventually { !store.busy && !store.libraryLoading && store.library?.total == 320 }
        XCTAssertTrue(store.chosen.isEmpty)
    }

    @MainActor
    func testSelectAllShowsEveryReferenceItChoosesAndANewerClickWins() async throws {
        let fixture = try Fixture()
        _ = try fixture.identifyDaemon()
        let shelf = try fixture.shelf()
        let store = HomeStore(engine: fixture.client(), libraryFile: shelf, openPicker: {},
                              useLibrary: { _ in }, dropPDF: { _ in })
        defer { store.close() }
        await store.load()
        try await eventually { store.library != nil }
        let file = fixture.root.appendingPathComponent("Invented parcels.bib")
        try (0..<320).map { "@book{p\($0), title = {Invented parcel \($0)}, year = {2025}}\n" }.joined()
            .write(to: file, atomically: true, encoding: .utf8)
        store.select(.library)
        store.changeLibrary(.readIntake(paths: [file.path], text: ""))
        try await eventually { store.card != nil && !store.busy }
        store.press(.main)
        try await eventually { !store.busy && !store.libraryLoading && store.library?.total == 320 }
        XCTAssertEqual(store.libraryRows.count, 320)
        XCTAssertEqual(store.chosen, Set(store.libraryRows.map(\.item)))
        XCTAssertEqual(Set(store.libraryRows.map(\.item)).count, 320)
        let order = try XCTUnwrap(store.library?.query.revision)

        store.selectAllLibraryItems()
        let clicked = try XCTUnwrap(store.libraryRows.first?.item)
        store.selectLibraryItems([clicked, store.libraryRows[1].item])
        try await eventually { !store.libraryLoading }
        XCTAssertEqual(store.chosen.count, 2)

        store.selectAllLibraryItems()
        try await eventually { !store.libraryLoading && store.chosen.count == 320 }
        XCTAssertEqual(Set(store.libraryRows.map(\.item)), store.chosen)

        let last = try XCTUnwrap(store.libraryRows.last?.item)
        store.selectLibraryItems([last])
        try await eventually { !store.libraryLoading && store.library?.selected?.item == last }
        XCTAssertEqual(store.libraryRows.count, 320)
        XCTAssertEqual(store.library?.rows.count, 0)
        XCTAssertEqual(store.library?.query.revision, order)

        store.setLibraryFilter(\.query, to: "parcel 319")
        try await eventually { !store.libraryLoading && store.library?.total == 1 }
        XCTAssertNotEqual(store.library?.query.revision, order)
        store.selectAllLibraryItems()
        try await eventually { !store.libraryLoading && store.chosen.count == 1 }
        store.toggleReferencePane()
        XCTAssertEqual(store.library?.selected?.item, store.chosen.first)
        XCTAssertFalse(try XCTUnwrap(store.library?.selected).details.isEmpty)

        store.libraryNotice = .init(text: "Missing PDF", problem: true)
        store.libraryNotice = nil
        XCTAssertEqual(store.libraryAnnouncement, "Missing PDF")
        store.libraryNotice = .init(text: "Copied")
        XCTAssertEqual(store.libraryAnnouncement, "Copied")
        store.dismissLibraryNotice()
        XCTAssertNil(store.libraryNotice)
    }

    @MainActor
    func testWindowFollowsTheLibraryTheOthersChose() async throws {
        let fixture = try Fixture()
        _ = try fixture.identifyDaemon()
        let old = fixture.root.appendingPathComponent("Old harbor.bib")
        let untouched = "@book{o, title = {Invented harbor}, year = {2025}}\n"
        try untouched.write(to: old, atomically: true, encoding: .utf8)
        let store = HomeStore(engine: fixture.client(), libraryFile: old, openPicker: {},
                              useLibrary: { _ in XCTFail("the library that was left came back") }, dropPDF: { _ in })
        let window = HomeWindow(store: store, additions: nil) {}
        defer { window.close() }
        await store.load()
        store.select(.library)
        store.readOverview()
        try await eventually { store.overview?.path == old.path && !store.busy }
        let earlier = try XCTUnwrap(window.window)
        earlier.orderFrontRegardless()
        let frame = earlier.frame
        let shown = try XCTUnwrap(earlier.contentViewController)
        let incoming = fixture.root.appendingPathComponent("New harbor.bib")
        try Data("@book{new,title={Invented Clouds}}".utf8).write(to: incoming)
        store.changeLibrary(.readMerge(path: incoming.path))
        XCTAssertTrue(store.busy)

        let next = HomeStore(engine: fixture.client(), libraryFile: fixture.library, openPicker: {},
                             useLibrary: { _ in }, dropPDF: { _ in })
        window.show(next)
        XCTAssertTrue(window.store === next)
        // Refilling the open window could stop Ibis, so another library gets its own in the same place.
        XCTAssertFalse(window.window === earlier)
        XCTAssertFalse(earlier.isVisible)
        // What the earlier window showed, with its rows and its library, must not come along.
        XCTAssertFalse(window.window?.contentViewController === shown)
        XCTAssertEqual(window.window?.isVisible, true)
        XCTAssertEqual(next.section, .library)
        XCTAssertEqual(window.window?.frame, frame)
        XCTAssertNil(next.overview)
        try await eventually { next.overview != nil }
        XCTAssertNotEqual(next.overview?.path, old.path)
        XCTAssertNil(next.card)
        XCTAssertNil(store.card)
        // A dialog or file panel opened before the change can still answer to the earlier store.
        XCTAssertTrue(store.busy)
        store.refresh()
        store.undoReceipt()
        XCTAssertTrue(store.busy)
        XCTAssertEqual(try String(contentsOf: old, encoding: .utf8), untouched)
    }

    @MainActor
    func testMergeSheetKeepsTheCurrentSelectionAndUsesLibraryUndo() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let shelf = try fixture.shelf()
        let other = fixture.root.appendingPathComponent("Mira.bib")
        try Data("@book{mist,title={Invented Mist},author={Fen, May},year=2023}".utf8).write(to: other)
        let store = HomeStore(engine: fixture.client(), libraryFile: shelf, openPicker: {},
                              useLibrary: { _ in }, dropPDF: { _ in })
        let controller = HomeWindow(store: store, additions: nil, closed: {})
        controller.showWindow(nil)
        defer { controller.close() }
        try await eventually { store.library != nil && !store.busy }
        XCTAssertTrue(store.overview?.actions.contains { $0.target == .merge(extensions: ["bib"]) } == true)
        store.drop([other])
        try await eventually { store.card != nil && controller.window?.attachedSheet != nil && !store.busy }
        let first = try XCTUnwrap(store.card)
        let sheet = try XCTUnwrap(controller.window?.attachedSheet)
        // Exercise the sheet's actions through the store so the test can run in the background.
        let row = try XCTUnwrap(first.rows.first { $0.tick != nil })
        XCTAssertTrue(row.tick?.on == true && first.button(.main)?.enabled == true)
        store.answer(.set(on: false, row: row.id), revision: first.revision)
        try await eventually { !store.busy && store.card?.button(.main)?.enabled == false }
        let second = try XCTUnwrap(store.card)
        XCTAssertTrue(controller.window?.attachedSheet === sheet)
        XCTAssertNotEqual(second.revision, first.revision)
        XCTAssertEqual(second.rows.first { $0.id == row.id }?.tick?.on, false)
        store.answer(.press(button: .main, file: nil), revision: first.revision)
        XCTAssertFalse(store.busy)
        XCTAssertTrue(try Data(contentsOf: shelf).isEmpty)
        store.showingSheet = false
        try await eventually { controller.window?.attachedSheet == nil && !store.showingSheet }
        store.answer(.press(button: .main, file: nil), revision: second.revision)
        XCTAssertFalse(store.busy)

        store.changeLibrary(.readMerge(path: other.path))
        try await eventually { store.card != nil && !store.busy && controller.window?.attachedSheet != nil }
        store.press(.main)
        try await eventually { store.busy || store.libraryNotice?.change != nil }
        store.press(.main)
        try await eventually {
            !store.busy && !store.libraryLoading && controller.window?.attachedSheet == nil
                && store.libraryNotice?.change != nil && store.library?.undo?.change == store.libraryNotice?.change
        }
        XCTAssertNil(store.receipt)
        XCTAssertTrue(try String(contentsOf: shelf, encoding: .utf8).contains("mist"))
        store.libraryUndo()
        try await eventually { !store.busy && !store.libraryLoading && store.library?.undo == nil }
        XCTAssertTrue(try Data(contentsOf: shelf).isEmpty)
    }

    @MainActor
    func testMergeTextPreviewReplacesTheSheetAndCanGoBackWithoutWriting() async throws {
        let fixture = try Fixture()
        _ = try fixture.identifyDaemon()
        let shelf = try fixture.shelf()
        let other = fixture.root.appendingPathComponent("Mira.bib")
        let text = fixture.root.appendingPathComponent("Mira.md")
        let ours = Data("@book{fen,title={Clouds},author={Fen, May},year=2023}".utf8)
        try ours.write(to: shelf)
        try Data("@book{fen,title={Mist},author={Lee, Eva},year=2025}".utf8).write(to: other)
        try Data("[@fen]".utf8).write(to: text)
        let store = HomeStore(engine: fixture.client(), libraryFile: shelf, openPicker: {},
                              useLibrary: { _ in }, dropPDF: { _ in })
        defer { store.close() }
        await store.load()
        store.changeLibrary(.readMerge(path: other.path))
        try await eventually { !store.busy && store.card?.button(.more)?.ask != nil }
        let first = try XCTUnwrap(store.card)
        store.press(.more, file: text.path)
        try await eventually { !store.busy && store.card?.button(.back) != nil }
        let preview = try XCTUnwrap(store.card)
        store.answer(.press(button: .main, file: nil), revision: first.revision)
        XCTAssertFalse(store.busy)
        store.press(.back)
        try await eventually { !store.busy && store.card != nil && store.card?.button(.back) == nil }
        store.answer(.press(button: .main, file: nil), revision: preview.revision)
        XCTAssertFalse(store.busy)
        XCTAssertEqual(try Data(contentsOf: shelf), ours)
        XCTAssertEqual(try String(contentsOf: text, encoding: .utf8), "[@fen]")
    }

    @MainActor
    func testDroppingOnePDFUsesTheRowUnderThePointerAndLibraryUndo() async throws {
        let fixture = try Fixture()
        _ = try fixture.identifyDaemon()
        let shelf = try fixture.shelf()
        let before = Data("@book{fern,title={Invented fern}}\n@book{moss,title={Invented moss}}\n".utf8)
        try before.write(to: shelf)
        let pdf = fixture.root.appendingPathComponent("Field notes.PDF")
        let bytes = inventedPDF(pages: ["Invented field notes."])
        try bytes.write(to: pdf)
        let store = HomeStore(engine: fixture.client(), libraryFile: shelf, openPicker: {},
                              useLibrary: { _ in }, dropPDF: { _ in XCTFail("Unexpected PDF lookup") })
        defer { store.close() }
        await store.load()
        try await eventually { !store.libraryLoading && store.libraryRows.count == 2 }
        let target = try XCTUnwrap(store.libraryRows.first { $0.key == "fern" })
        let other = try XCTUnwrap(store.libraryRows.first { $0.key == "moss" })
        XCTAssertTrue(target.canAttach)
        store.drop([pdf], on: target)
        store.selectLibraryItems([other.item])
        try await eventually { !store.busy && !store.libraryLoading && store.library?.undo != nil }
        XCTAssertEqual(store.libraryRows.filter(\.hasPdf).map(\.item), [target.item])
        XCTAssertEqual(store.libraryRows.count, 2)
        store.libraryUndo()
        try await eventually { !store.busy && !store.libraryLoading && store.library?.undo == nil }
        XCTAssertEqual(try Data(contentsOf: shelf), before)
        XCTAssertEqual(try Data(contentsOf: pdf), bytes)

        store.drop([pdf])
        try await eventually { store.card != nil }
        XCTAssertEqual(try Data(contentsOf: shelf), before)
    }

    @MainActor
    func testRefusedLibraryUndoReadsTheFileAgainAndReportsEachFailure() async throws {
        let fixture = try Fixture()
        _ = try fixture.identifyDaemon()
        let shelf = try fixture.shelf()
        func replace(_ key: String) throws {
            try Data("@book{\(key),title={Invented \(key)}}\n".utf8).write(to: shelf, options: .atomic)
        }
        try replace("fern")
        let undo = HomeLibraryChange.undo(change: "0000000000000000")
        let store = HomeStore(engine: fixture.client(), libraryFile: shelf, openPicker: {},
                              useLibrary: { _ in }, dropPDF: { _ in }, startHome: { request in
                                  XCTAssertEqual(request.work, .libraryChange(change: undo))
                                  let job = EngineClient.HomeJobs.makeStream()
                                  job.continuation.yield(HomeJobState(cancellable: false, id: 42, openedDocument: nil,
                                                                      result: nil, running: false, status: "Undo refused"))
                                  job.continuation.finish()
                                  return job.stream
                              })
        defer { store.close() }
        await store.load()
        try await eventually { store.libraryRows.first?.key == "fern" }
        for key in ["moss", "reeds"] {
            try replace(key)
            store.changeLibrary(undo)
            try await eventually { !store.busy && !store.libraryLoading && store.libraryRows.first?.key == key }
            XCTAssertEqual(store.libraryProblem, "Undo refused")
            store.dismissLibraryNotice()
            XCTAssertNil(store.libraryProblem)
        }
    }

    @MainActor
    func testLibraryDropWaitsForRunningJobAndKeepsItsDestination() async throws {
        let fixture = try Fixture()
        _ = try fixture.identifyDaemon()
        let engine = fixture.client()
        let held = EngineClient.HomeJobs.makeStream()
        let addition = HomeWork.libraryChange(change: .undo(change: "0000000000000000"))
        var requests: [HomeStartRequest] = []
        let store = HomeStore(engine: engine, libraryFile: fixture.library, openPicker: {},
                              useLibrary: { _ in }, dropPDF: { _ in XCTFail("Expected a Library import") }, startHome: { request in
                                  requests.append(request)
                                  if request.work == addition { return held.stream }
                                  return try await engine.startHome(request)
                              })
        defer { store.close() }
        await store.load()
        store.changeLibrary(.undo(change: "0000000000000000"))
        try await eventually { requests.count == 1 }
        store.drop([fixture.library])
        store.show(.addedByAi)
        XCTAssertEqual(requests.count, 1)

        held.continuation.yield(HomeJobState(cancellable: false, id: 42, openedDocument: nil,
                                            result: .libraryChanged(items: [], message: "", problem: false, undo: nil), running: false, status: ""))
        held.continuation.finish()
        try await eventually { requests.count == 2 && !store.busy }
        XCTAssertEqual(requests.last?.work, .libraryChange(change: .dropFiles(paths: [fixture.library.path])))
        XCTAssertEqual(store.libraryFilters.list, .addedByAi)
    }

    @MainActor
    func testDocumentChooserForwardsThePathAndUpdatesTheWindowTitle() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let manuscript = fixture.root.appendingPathComponent("Field Notes.md")
        let missing = fixture.root.appendingPathComponent("Missing.md")
        try Data("Read [@vale2024lanterns] and [@inventedMissing].\n".utf8).write(to: manuscript)
        var requests: [HomeWork] = []
        var remembered: [URL] = []
        let store = HomeStore(engine: engine, libraryFile: fixture.library, openPicker: {},
                              useLibrary: { _ in }, dropPDF: { _ in },
                              startHome: { request in
                                  requests.append(request.work)
                                  return try await engine.startHome(request)
                              }, noteRecentDocument: { remembered.append($0) })
        let controller = HomeWindow(store: store, additions: nil, closed: {})
        controller.showWindow(nil)
        defer { controller.close() }
        let window = try XCTUnwrap(controller.window)
        // SwiftUI registers Search before AppKit finishes assembling the Library toolbar.
        try await eventually {
            store.library != nil && !store.libraryLoading && store.librarySearch?.window === window
        }
        let items = try XCTUnwrap(window.toolbar?.items.map(\.itemIdentifier))

        store.open(manuscript)
        try await eventually(details: "Opening should check the document and render its bibliography.",
                             observed: store.messages[.thisDocument]) { !store.busy && store.bibliography != nil }
        XCTAssertEqual(requests, [.openDocument(path: manuscript.path),
                                  .reviewBibliography(items: store.shownItems, style: nil, view: nil)])
        XCTAssertEqual(store.sidebarDocuments.first, manuscript)
        XCTAssertEqual(remembered, [manuscript])
        try await eventually { window.title == manuscript.lastPathComponent && store.librarySearch?.isEnabled == false }
        XCTAssertEqual(window.toolbar?.items.map(\.itemIdentifier), items)

        requests.removeAll()
        store.shareShown()
        try await eventually { !store.busy }
        // One citation has no reference, so the rest waits for a yes.
        let preview = try XCTUnwrap(store.card?.rows.compactMap(\.preview).first)
        XCTAssertFalse(preview.selectable)
        XCTAssertNil(preview.save)
        XCTAssertEqual(requests.count, 1, "Sharing the checked document should not reopen it.")
        guard case .shareCard(.checkedDocument(path: manuscript.path), _, nil)? = requests.first else {
            return XCTFail("\(requests)")
        }
        requests.removeAll()
        store.showingSheet = false
        XCTAssertTrue(store.open(missing))
        try await eventually { !store.busy }
        XCTAssertEqual(requests, [.openDocument(path: missing.path)])
        XCTAssertNil(store.reports[.thisDocument])
        XCTAssertNil(store.bibliography)
        XCTAssertNotNil(store.messages[.thisDocument])
        try await eventually { controller.window?.title == missing.lastPathComponent }
        XCTAssertEqual(remembered, [manuscript])
        XCTAssertTrue(store.sidebarDocuments.contains(manuscript))
        try FileManager.default.removeItem(at: manuscript)
        XCTAssertFalse(store.sidebarDocuments.contains(manuscript))
    }

    @MainActor
    func testManuscriptButtonRunsTheDisplayedRename() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let samples = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().appendingPathComponent("fixtures/manuscripts")
        let document = fixture.root.appendingPathComponent("lanterns.qmd")
        let library = fixture.root.appendingPathComponent("References.bib")
        try FileManager.default.copyItem(at: samples.appendingPathComponent("lanterns.qmd"), to: document)
        try FileManager.default.copyItem(at: samples.appendingPathComponent("lanterns.bib"), to: library)
        let original = try Data(contentsOf: document)
        let store = HomeStore(engine: fixture.client(), libraryFile: library, openPicker: {},
                              useLibrary: { _ in }, dropPDF: { _ in },
                              noteRecentDocument: { _ in })
        var rename: (() -> Void)?
        store.didShowAction = { action, perform in
            if action.labelId == "repair-key-fix-rename", let line = action.line {
                XCTAssertTrue(line.before.contains("clouds2052"))
                XCTAssertTrue(line.after.contains("clouds2025"))
                rename = perform
            }
        }
        defer { store.didShowAction = nil }
        let controller = HomeWindow(store: store, additions: nil, closed: {})
        controller.showWindow(nil)
        defer { controller.close() }
        try await eventually { store.model != nil }
        XCTAssertTrue(store.open(document))
        try await eventually { rename != nil && !store.busy }
        try XCTUnwrap(rename)()
        try await eventually { store.receipt?.document == document.path && !store.busy }
        store.undoReceipt()
        try await eventually { !store.busy }
        XCTAssertEqual(try Data(contentsOf: document), original)
    }

    @MainActor
    func testCancellingANormalOpenKeepsTheDocumentAlreadyShown() async throws {
        let fixture = try Fixture()
        let manuscript = fixture.root.appendingPathComponent("Cancelled.md")
        let document = HomeDocument(actions: [], name: manuscript.lastPathComponent, path: manuscript.path)
        let checking = HomeJobState(cancellable: true, id: 42, openedDocument: document, result: nil,
                                    running: true, status: "Checking citations…")
        let cancelled = HomeJobState(cancellable: false, id: checking.id, openedDocument: document, result: nil,
                                     running: false, status: "Canceled.")
        let changes = EngineClient.HomeJobs.makeStream()
        var remembered: [URL] = []
        let store = HomeStore(engine: fixture.client(), libraryFile: fixture.library, openPicker: {},
                              useLibrary: { _ in }, dropPDF: { _ in },
                              startHome: { request in
                                  XCTAssertEqual(request.work, .openDocument(path: manuscript.path))
                                  changes.continuation.yield(checking)
                                  return changes.stream
                              }, noteRecentDocument: { remembered.append($0) })
        XCTAssertTrue(store.open(manuscript))
        try await eventually { store.job?.running == true }
        XCTAssertEqual(store.document, document)
        store.cancel()
        changes.continuation.yield(cancelled)
        changes.continuation.finish()
        try await eventually { !store.busy }
        XCTAssertEqual(store.document, document)
        XCTAssertEqual(store.messages[.thisDocument], cancelled.status)
        XCTAssertTrue(remembered.isEmpty)
    }

    @MainActor
    func testASavedDocumentReplacesItsListInPlace() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let draft = fixture.root.appendingPathComponent("Saved.md")
        try Data("Read [@vale2024lanterns], [@inventedFirst] and [@inventedSecond].\n".utf8).write(to: draft)
        let engine = fixture.client()
        var works: [HomeWork] = []
        var emptied = false
        var refuseBibliography = false
        let store = HomeStore(engine: engine, libraryFile: fixture.library, openPicker: {},
                              useLibrary: { _ in }, dropPDF: { _ in }, startHome: { request in
                                  works.append(request.work)
                                  if refuseBibliography, case .reviewBibliography = request.work {
                                      let failed = EngineClient.HomeJobs.makeStream()
                                      failed.continuation.yield(HomeJobState(cancellable: false, id: 42, openedDocument: nil,
                                                                              result: nil, running: false, status: "List unavailable"))
                                      failed.continuation.finish()
                                      return failed.stream
                                  }
                                  return try await engine.startHome(request)
                              }, noteRecentDocument: { _ in })
        defer { store.close() }
        await store.load()
        store.open(draft)
        func line(_ key: String) -> Int? {
            store.reports[.thisDocument]?.findings.firstIndex { $0.text.contains(key) }
        }
        try await eventually { !store.busy && line("inventedFirst") != nil && line("inventedSecond") != nil }
        XCTAssertNotNil(store.bibliography)
        refuseBibliography = true
        let watching = store.$reports.dropFirst().sink { if $0[.thisDocument] == nil { emptied = true } }
        defer { watching.cancel() }
        store.showEvidence(try XCTUnwrap(line("inventedSecond")))
        try Data("Read [@vale2024lanterns] and [@inventedSecond].\n".utf8).write(to: draft)
        try await eventually { !store.busy && line("inventedFirst") == nil }
        XCTAssertTrue(works.contains(.checkDocumentLocal(path: draft.path)))
        XCTAssertEqual(store.messages[.thisDocument], "List unavailable")
        XCTAssertNil(store.bibliography, "Copy must not use the bibliography from the previous report.")
        XCTAssertFalse(emptied, "The old list stays until the new one is there.")
        XCTAssertEqual(store.evidence, line("inventedSecond"))
        XCTAssertNotNil(store.evidence)
    }

    /// The row chosen in the last check must not hide the works a search then finds.
    @MainActor
    func testANewReportShowsEveryFindingAndAFormSendsWhatWasTyped() async throws {
        let fixture = try Fixture()
        let offer = HomeOffer(number: 0, revision: 7)
        let answer = HomeWork.answered(offer: offer, values: [RecordValue(id: "label", value: "Invented chapter"),
                                                              RecordValue(id: "since", value: "2026-01-31")])
        let findings = ["Invented tides", "Invented lamps"].map {
            HomeFinding(action: nil, kind: .newWork, location: nil, place: nil, text: $0)
        }
        let report = HomeReport(actions: nil, batch: nil, card: nil, citations: nil, files: [], findings: findings, fixes: nil,
                                form: nil, link: nil, message: "", note: nil, saved: nil, tools: nil, undo: nil)
        var requests: [HomeWork] = []
        let store = HomeStore(engine: fixture.client(), libraryFile: fixture.library, openPicker: {},
                              useLibrary: { _ in }, dropPDF: { _ in }, startHome: { request in
                                  requests.append(request.work)
                                  let job = AsyncThrowingStream<HomeJobState, Error>.makeStream()
                                  job.continuation.yield(HomeJobState(cancellable: false, id: 1, openedDocument: nil,
                                                                      result: .report(report: report), running: false, status: ""))
                                  job.continuation.finish()
                                  return job.stream
                              })
        defer { store.close() }
        store.showEvidence(1)
        XCTAssertEqual(store.evidence, 1)
        store.run(answer, in: .thisDocument)
        try await eventually { !store.busy && store.reports[.thisDocument] == report }
        XCTAssertNil(store.evidence)
        XCTAssertEqual(requests.first, answer)
    }

    func testReviewerReplyReturnsOnlyTheUniqueReplacementThroughTheDaemon() async throws {
        let fixture = try Fixture()
        _ = try fixture.identifyDaemon()
        let home = fixture.client()
        let paper = fixture.root.appendingPathComponent("Study.txt")
        let letter = fixture.root.appendingPathComponent("Response.md")
        let draft = "Results\n\nWe counted six lanterns.\nThe river froze.\nThe river froze."
        let reply = "Line 1:\n“We counted four lanterns.”\n“The river froze.” (Line 4)"
        try Data(draft.utf8).write(to: paper)
        try Data(reply.utf8).write(to: letter)
        let opened = try await completed(.openDocument(path: paper.path), on: home, fixture: fixture)
        let compare = try XCTUnwrap(opened.openedDocument?.actions.first { $0.labelId == "reply-title" })
        guard case let .withFile(_, offer, _) = compare.target else { return XCTFail(compare.label) }
        let job = try await completed(.answered(offer: offer, values: [RecordValue(id: "file", value: letter.path)]),
                                      on: home, fixture: fixture)
        await home.closeHome()
        guard case let .report(report)? = job.result else { return XCTFail(job.status) }
        XCTAssertEqual(report.findings.count, 2)
        let first = try XCTUnwrap(report.findings.first?.action)
        guard case let .copyText(_, text) = first.target else { return XCTFail(first.label) }
        XCTAssertEqual(text, "“We counted six lanterns.” (Line 3)")
        XCTAssertNil(report.findings.last?.action)
        XCTAssertEqual(try Data(contentsOf: paper), Data(draft.utf8))
        XCTAssertEqual(try Data(contentsOf: letter), Data(reply.utf8))
    }

    func testHomeJobsThroughTheDaemon() async throws {
        let fixture = try Fixture()
        _ = try fixture.identifyDaemon()
        let home = fixture.client()
        let model = try await home.requestHomeModel(.init(language: .enUS))
        XCTAssertEqual(model.sections.map(\.section), [.library, .thisDocument])

        let manuscript = fixture.root.appendingPathComponent("Invented.md")
        try Data("Read [@vale2024lanterns] and [@inventedMissing].\n".utf8).write(to: manuscript)
        let job = try await completed(.checkDocument(path: manuscript.path), on: home, fixture: fixture)
        guard case let .report(report)? = job.result else {
            return XCTFail(job.status)
        }
        let tools = try XCTUnwrap(report.tools)
        XCTAssertEqual(tools.exports.map(\.format), model.exports.map(\.format))
        XCTAssertEqual(tools.exports.first { $0.format == .readingListMarkdown }?.file.basename, "Invented-References")
        XCTAssertNil(tools.finish)
        let finding = try XCTUnwrap(report.findings.first)
        XCTAssertEqual(finding.place?.line, 1)
        XCTAssertTrue(finding.text.contains("inventedMissing"))
        await home.closeHome()
    }

    @MainActor
    func testDocumentAddShowsItsInlineReviewAndRefreshesAfterApplyAndUndo() async throws {
        let fixture = try Fixture()
        let library = fixture.root.appendingPathComponent("Library.bib")
        let refs = fixture.root.appendingPathComponent("refs.bib")
        let draft = fixture.root.appendingPathComponent("draft.tex")
        let original = Data("@book{kept2020, title={Kept}, year={2020}}\n".utf8)
        let manuscript = Data("\\cite{vale2026lantern}, \\cite{kept2020}, \\cite{lantern2025}.\n\\bibliography{refs}\n".utf8)
        try Data("@book{lantern2026, author={Vale, Ada}, title={An Invented Lantern}, year={2026}}\n".utf8)
            .write(to: library)
        try original.write(to: refs)
        try manuscript.write(to: draft)
        try fixture.identifyDaemon()
        let engine = fixture.client()
        var checks = 0
        let store = HomeStore(engine: engine, libraryFile: library, openPicker: {},
                              useLibrary: { _ in }, dropPDF: { _ in },
                              startHome: { request in
                                  if request.work == .checkDocument(path: draft.path)
                                      || request.work == .recheckDocument(path: draft.path) { checks += 1 }
                                  return try await engine.startHome(request)
                              }, noteRecentDocument: { _ in })
        store.open(draft, checkOnline: true)
        try await eventually { !store.busy }
        let report = try XCTUnwrap(store.reports[.thisDocument])
        let index = try XCTUnwrap(report.findings.firstIndex {
            if case .change? = $0.action?.target { return true }
            return false
        })
        store.perform(try XCTUnwrap(report.findings[index].action), finding: index)
        try await eventually { !store.busy }
        let review = try XCTUnwrap(store.inlineReview(at: index))
        XCTAssertNil(store.inlineReview(at: index + 1))
        XCTAssertNil(store.inlineReview())
        XCTAssertNil(store.batchReview)
        store.applyReview(review)
        try await eventually { !store.busy }
        XCTAssertEqual(checks, 2)
        XCTAssertEqual(store.receipt?.document, draft.path)
        store.undoReceipt()
        try await eventually { !store.busy }
        XCTAssertEqual(checks, 3)
    }

    @MainActor
    func testDatasetCitationOffersANewSetInLibraryAndCLI() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        let library = fixture.root.appendingPathComponent("Invented.bib")
        let original = "@dataset{tides, title={Invented Tides}, author={Vale, Avery}, year={2025}, version={1.2}}"
        try Data(original.utf8).write(to: library)
        try FileManager.default.createDirectory(at: fixture.settings.deletingLastPathComponent(),
                                                withIntermediateDirectories: true)
        try Data(#"{"online_actions":false,"paste":false}"#.utf8).write(to: fixture.settings)
        try fixture.identifyDaemon()
        let picker = fixture.client()
        let opened = try await picker.openWhenRead(PickerOpenRequest(app: "com.apple.TextEdit", appRun: nil, choose: nil,
            editor: nil, file: library.path, historyDocument: nil, identity: nil, language: .enUS, practice: nil,
            presentation: nil, reload: nil, resume: false, site: nil, summoned: true, vault: nil, writerToken: nil))
        let first = try await picker.find("tides", in: opened.revision)
        try await picker.confirmCopy(in: first)
        let updated = Data(original.replacingOccurrences(of: "1.2", with: "2.0").utf8)
        try updated.write(to: library)
        let store = HomeStore(engine: fixture.client(), libraryFile: library, openPicker: {},
                              useLibrary: { _ in }, dropPDF: { _ in })
        let controller = HomeWindow(store: store, additions: nil, closed: {})
        controller.showWindow(nil)
        defer { controller.close() }
        let check = { store.overview?.actions.first { $0.isLibraryReport } }
        try await eventually { check() != nil && !store.busy }
        store.perform(try XCTUnwrap(check()))
        try await eventually { !store.busy && store.reports[.library] != nil }
        let row = try XCTUnwrap(store.reports[.library]?.findings.first { finding in
            if case .saveRevision = finding.action?.target { return true }
            return false
        })
        XCTAssertTrue(row.text.contains("1.2") && row.text.contains("2.0"))
        let destination = fixture.root.appendingPathComponent("Revised.json")
        func cli(_ extra: [String]) throws -> String {
            let process = Process()
            let pipe = Pipe()
            process.executableURL = fixture.binary
            process.arguments = ["reference-set", destination.path, "--file", library.path, "--cited", "tides"] + extra
            process.environment = ProcessInfo.processInfo.environment.merging(fixture.sealed) { $1 }
            process.standardOutput = pipe
            try process.run()
            let text = String(decoding: pipe.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
            process.waitUntilExit()
            if !extra.isEmpty { XCTAssertEqual(process.terminationStatus, 0, text) }
            return text
        }
        let preview = try cli([])
        XCTAssertFalse(FileManager.default.fileExists(atPath: destination.path))
        let token = try XCTUnwrap(preview.components(separatedBy: "--confirm ").dropFirst().first, preview)
        _ = try cli(["--confirm", token.trimmingCharacters(in: .whitespacesAndNewlines)])
        let records = try JSONSerialization.jsonObject(with: Data(contentsOf: destination)) as? [[String: Any]]
        XCTAssertEqual(records?.count, 1)
        XCTAssertEqual(records?.first?["version"] as? String, "2.0")
        XCTAssertEqual(try Data(contentsOf: library), updated)
    }

    @MainActor
    func testCheckLibraryShowsInlineReviewAndIgnoresAStaleConfirmation() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        let library = fixture.root.appendingPathComponent("Invented.bib")
        let original = Data("""
            @article{fen2025, author={Fen, Rui}, title={Invented Bridges}, year={2025}, doi={https://doi.org/10.5555/Bridges}}
            @book{vale2026, author={Vale, Ada}, title={An Invented Lantern}, year={2026}, publisher={Fictional Press}, doi={not-a-doi}}
            """.utf8)
        try original.write(to: library)
        try FileManager.default.createDirectory(at: fixture.settings.deletingLastPathComponent(),
                                                withIntermediateDirectories: true)
        try Data(#"{"online_actions":false}"#.utf8).write(to: fixture.settings)
        try fixture.identifyDaemon()
        let store = HomeStore(engine: fixture.client(), libraryFile: library, openPicker: {},
                              useLibrary: { _ in }, dropPDF: { _ in })
        let checkLibrary = { store.overview?.actions.first { $0.isLibraryReport } }
        let controller = HomeWindow(store: store, additions: nil, closed: {})
        controller.showWindow(nil)
        defer { controller.close() }
        try await eventually { store.model != nil }
        try await eventually(details: "The Library's menu should offer Check Library.") {
            checkLibrary() != nil && !store.busy
        }
        store.setLibraryFilter(\.query, to: "fen")
        try await eventually { !store.libraryLoading && store.libraryRows.count == 1 }
        let selected = try XCTUnwrap(store.libraryRows.first?.item)
        store.selectLibraryItems([selected])
        store.perform(try XCTUnwrap(checkLibrary()))
        try await eventually(details: "The library check should preview one DOI correction inline.",
                             observed: store.messages[.library]) {
            !store.busy && store.inlineReview() != nil
        }

        let fixes = try XCTUnwrap(store.reports[.library]?.fixes)
        XCTAssertNil(controller.window?.attachedSheet)
        XCTAssertTrue(store.showingLibraryCheck)
        let cancelled = try XCTUnwrap(store.inlineReview())
        XCTAssertEqual(cancelled.changes.presentation, .inline)
        store.leaveLibraryCheck(restoreFocus: true)
        XCTAssertFalse(store.showingLibraryCheck)
        XCTAssertNil(store.reviewing)
        XCTAssertEqual(store.libraryFilters.query, "fen")
        XCTAssertEqual(store.librarySelection, selected)
        store.applyReview(cancelled)
        XCTAssertFalse(store.busy)
        store.setLibraryFilter(\.query, to: "")
        store.perform(try XCTUnwrap(checkLibrary()))
        try await eventually { !store.busy && store.inlineReview() != nil }
        let review = try XCTUnwrap(store.inlineReview())
        store.applyReview(cancelled)
        XCTAssertFalse(store.busy)
        XCTAssertNotEqual(store.reports[.library]?.fixes, fixes, "A new check makes a new offer.")
        store.applyReview(review)
        store.applyReview(review)
        try await eventually { store.library?.undo != nil && !store.busy }
        XCTAssertNil(store.receipt)
        let window = try XCTUnwrap(controller.window)
        store.shortcuts = try await store.engine.readSettings().homeShortcuts
        let find = try keyEvent("f", key: UInt16(kVK_ANSI_F), flags: .command, to: window)
        XCTAssertTrue(window.performKeyEquivalent(with: find))
        try await eventually { window.firstResponder is NSTextView }
        let editor = try XCTUnwrap(window.firstResponder as? NSTextView)
        XCTAssertTrue(store.librarySearch?.hasFocus == true)
        editor.insertText("fen", replacementRange: editor.selectedRange())
        try await eventually { store.libraryFilters.query == "fen" && editor.undoManager?.canUndo == true }
        let undo = try keyEvent("z", key: UInt16(kVK_ANSI_Z), flags: .command, to: window)
        XCTAssertFalse(window.performKeyEquivalent(with: undo))
        // The menu bar has the same keys, and a French keyboard types & on the key for 1.
        let commands = CommandMenu(picker: nil).items(for: window)
        XCTAssertEqual(commands.map(\.keyEquivalent), ["f", "n", "i", "r", "1", "2"])
        XCTAssertEqual(commands.filter { $0.title.isEmpty }, [])
        // Undo is the Edit menu's until the person gives it another key.
        let standard = store.shortcuts
        store.shortcuts = standard.map { shortcut in
            shortcut.command != .undoChange ? shortcut : HomeShortcut(
                command: .undoChange, keys: [PickerKeyChord(key: "u", modifiers: [.command])], title: shortcut.title)
        }
        XCTAssertEqual(CommandMenu(picker: nil).items(for: window).map(\.keyEquivalent).filter { !commands.map(\.keyEquivalent).contains($0) }, ["u"])
        store.shortcuts = standard
        XCTAssertTrue(window.performKeyEquivalent(
            with: try keyEvent("&", key: UInt16(kVK_ANSI_1), flags: .command, to: window)))
        // From the field up, as the Edit menu does. NSApp finds no field while another app is in front.
        XCTAssertTrue(editor.tryToPerform(Selector(("undo:")), with: nil))
        XCTAssertEqual(editor.string, "")
        editor.insertText("fen", replacementRange: editor.selectedRange())
        let escape = try keyEvent("\u{1b}", key: UInt16(kVK_Escape), flags: [], to: window)
        window.sendEvent(escape)
        try await eventually { store.libraryFilters.query.isEmpty && editor.string.isEmpty }
        XCTAssertTrue(store.librarySearch?.hasFocus == true)
        window.sendEvent(escape)
        try await eventually { store.librarySearch?.hasFocus == false }
        XCTAssertFalse(store.busy)
        XCTAssertNotNil(store.library?.undo)
        // Someone else changed the entry, so Undo is refused. It stays, and works once the entry is as Ibis left it.
        let corrected = try Data(contentsOf: library)
        let edited = String(decoding: corrected, as: UTF8.self).replacingOccurrences(of: "Bridges}, year", with: "Viaducts}, year")
        XCTAssertNotEqual(Data(edited.utf8), corrected)
        try Data(edited.utf8).write(to: library)
        store.libraryUndo()
        try await eventually { store.messages[.library] != nil && !store.busy }
        XCTAssertNotNil(store.library?.undo)
        try corrected.write(to: library)
        store.libraryUndo()
        try await eventually { store.library?.undo == nil && !store.busy }

        let manuscript = fixture.root.appendingPathComponent("Invented.md")
        try Data("An invented chapter.\n".utf8).write(to: manuscript)
        XCTAssertTrue(store.open(manuscript))
        try await eventually { store.section == .thisDocument && !store.busy }
        XCTAssertTrue(window.performKeyEquivalent(with: find))
        try await eventually { store.section == .library && store.librarySearch?.hasFocus == true }
        XCTAssertEqual(store.document?.path, manuscript.path)
    }

    func testCitedListsADeliveryByDocumentAndHonorsTheHistorySwitch() async throws {
        let fixture = try Fixture()
        _ = try fixture.identifyDaemon()
        let picker = fixture.client()
        let home = fixture.client()
        let document = PickerHistoryDocument(identity: String(repeating: "a", count: 64), name: "Invented Draft.md")
        let opening = try await picker.openWhenRead(PickerOpenRequest(
            app: "com.apple.TextEdit", appRun: nil, choose: nil, editor: nil, file: fixture.library.path, historyDocument: document,
            identity: nil, language: .enUS, practice: nil, presentation: nil, reload: nil, resume: nil, site: nil, summoned: nil, vault: nil, writerToken: nil
        ))
        let reply = try await picker.find("lanterns", in: opening.revision)
        try await picker.confirmCopy(in: reply)
        _ = try await home.requestHomeOverview(.init(again: false, language: .enUS, libraryFile: fixture.library.path))
        let history = try await browse(.cited, on: home)
        let place = try XCTUnwrap(history.lists.first { $0.app != nil })
        XCTAssertEqual(place.app, "com.apple.textedit")
        XCTAssertTrue(place.title.contains(document.name))
        for list in [.cited, place.id] {
            let titles = try await browse(list, on: home).rows.map(\.title)
            XCTAssertEqual(titles, ["Invented lanterns of North Quay"])
        }
        let recents = try await home.readSettings().recentCopies
        XCTAssertEqual(recents?.map(\.action.bibliography), [false, true])
        for copy in recents ?? [] {
            let result = try await home.requestSystemAction(.init(action: .recent(copy: copy.action),
                                                           file: fixture.library.path, language: .enUS))
            guard case let .citation(content) = result else { return XCTFail("Expected a citation") }
            if copy.action.bibliography {
                XCTAssertTrue(content.text.contains("Invented lanterns of North Quay"))
                XCTAssertTrue(content.text.contains("Vale"))
                XCTAssertNotEqual(content.text, reply.citation?.text)
            } else {
                XCTAssertEqual(content.text, reply.citation?.text)
            }
        }

        let settings = try Data(contentsOf: fixture.settings)
        var updated = try XCTUnwrap(JSONSerialization.jsonObject(with: settings) as? [String: Any])
        updated["recent_citations"] = false
        try JSONSerialization.data(withJSONObject: updated).write(to: fixture.settings, options: .atomic)
        let hidden = try await browse(.cited, on: home)
        XCTAssertTrue(hidden.rows.isEmpty)
        XCTAssertTrue(hidden.lists.allSatisfy { $0.app == nil })
        await home.closeHome()
    }

    private func browse(_ list: HomeLibraryListId, on home: EngineClient) async throws -> HomeLibraryView {
        let query = HomeLibraryQuery(list: list, offset: 0, pdf: nil, query: "", revision: nil, selected: nil, sort: nil,
                                     source: nil, year: nil)
        return try await home.requestHomeBrowse(.init(language: .enUS, query: query, selectAll: nil, selection: nil))
    }

    private func completed(_ work: HomeWork, on home: EngineClient, fixture: Fixture) async throws -> HomeJobState {
        try await home.runHome(HomeStartRequest(basis: nil, language: .enUS, libraryFile: fixture.library.path, work: work))
    }
}

private extension HomeCard {
    func button(_ role: CardRole) -> CardButton? { buttons.first { $0.role == role } }
}

private extension HomeStore {
    @MainActor
    func press(_ role: CardRole, file: String? = nil) {
        guard let card else { return }
        answer(.press(button: role, file: file), revision: card.revision)
    }
}
