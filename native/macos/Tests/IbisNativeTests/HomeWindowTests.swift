import AppKit
import XCTest
@testable import IbisNative

final class HomeWindowTests: XCTestCase {
    @MainActor
    func testOpeningTheWindowLoadsSectionsAndFollowsTheirToolbarTitles() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = HomeStore(engine: fixture.client(), libraryFile: fixture.library, openPicker: {},
                              useLibrary: { _ in }, dropPDF: { _ in })
        // Built as the app builds it: the Added by AI page draws its list only with additions.
        let additions = AiAdditions(engine: fixture.client())
        let controller = HomeWindow(store: store, additions: additions, closed: {})
        controller.showWindow(nil)
        defer { controller.close() }
        try await eventually { store.model != nil }
        let window = try XCTUnwrap(controller.window)
        XCTAssertGreaterThanOrEqual(window.frame.width, 720)
        XCTAssertGreaterThanOrEqual(window.frame.height, 480)
        let sections = try XCTUnwrap(store.model?.sections)
        XCTAssertEqual(sections.first?.section, .library)
        let library = try XCTUnwrap(sections.first?.title)
        try await eventually { window.title == library }
        XCTAssertTrue(store.select(index: sections.count - 1))
        try await eventually { window.title == sections[sections.count - 1].title }
        // Share opens its sheet with the chosen references, never an empty page.
        store.share([HomeReference(item: ItemRef(key: "vale2024lanterns", library: "fixture"), title: "Lanterns")])
        XCTAssertTrue(store.sharing)
        XCTAssertEqual(window.title, sections[sections.count - 1].title)
    }

    @MainActor
    func testLibraryKeepsSelectionThroughRefreshAndDocumentSwitch() async throws {
        let fixture = try Fixture()
        _ = try fixture.identifyDaemon()
        let store = HomeStore(engine: fixture.client(), libraryFile: nil, openPicker: {},
                              useLibrary: { _ in }, dropPDF: { _ in },
                              noteRecentDocument: { _ in })
        defer { store.close() }
        await store.load()
        try await eventually { store.library != nil }

        let title = "Invented marsh clocks"
        let blank = try await store.recordForm(item: nil, draft: nil)
        store.changeLibrary(.save(draft: RecordDraft(itemType: blank.itemType, original: nil,
            people: [RecordPerson(name: .person(family: "Fen", given: "Rin"), origin: nil, role: .author)],
            values: [RecordValue(id: "title", value: title), RecordValue(id: "issued", value: "2025")])))
        try await eventually { !store.busy && store.library?.selected?.title == title }
        let row = try XCTUnwrap(store.library?.selected)

        let manuscript = fixture.root.appendingPathComponent("Invented marsh.md")
        try Data("An invented note.\n".utf8).write(to: manuscript)
        XCTAssertTrue(store.open(manuscript))
        try await eventually { store.section == .thisDocument && !store.busy }
        XCTAssertEqual(store.sidebarDocuments.first, manuscript)

        store.select(.library)
        store.refresh()
        try await eventually { !store.libraryLoading && store.library?.selected?.item == row.item }
        XCTAssertEqual(store.librarySelection, row.item)
    }

    @MainActor
    func testSavedLibrarySearchSwitchesEffectiveFiltersAndAllowsEditingThem() async throws {
        let fixture = try Fixture()
        _ = try fixture.identifyDaemon()
        let store = HomeStore(engine: fixture.client(), libraryFile: nil, openPicker: {},
                              useLibrary: { _ in }, dropPDF: { _ in })
        defer { store.close() }
        await store.load()
        try await eventually { store.library != nil }

        let saved = HomeLibraryQuery(collection: nil, offset: 0, pdf: .without, query: "Invented reeds",
                                     savedSearch: nil, selected: nil, sort: .title, source: nil, trash: true, year: nil)
        store.changeLibrary(.saveSearch(name: "Invented discarded reeds", query: saved))
        try await eventually { !store.busy && store.library?.savedSearches.count == 1 }
        let id = try XCTUnwrap(store.library?.savedSearches.first?.id)
        store.selectLibrarySearch(id)
        try await eventually { store.library?.query.savedSearch == id }

        XCTAssertEqual(store.displayedLibraryFilters.query, saved.query)
        XCTAssertEqual(store.displayedLibraryFilters.pdf, saved.pdf)
        XCTAssertEqual(store.displayedLibraryFilters.sort, saved.sort)
        XCTAssertTrue(store.displayedLibraryFilters.trash)

        store.setLibraryFilter(\.trash, to: false)
        try await eventually { !store.libraryLoading && store.library?.query.trash == false }
        XCTAssertNil(store.library?.query.savedSearch)
        XCTAssertEqual(store.library?.query.query, saved.query)
        XCTAssertEqual(store.library?.query.pdf, saved.pdf)
    }

    @MainActor
    func testSelectAllShowsEveryReferenceItChoosesAndANewerClickWins() async throws {
        let fixture = try Fixture()
        _ = try fixture.identifyDaemon()
        let store = HomeStore(engine: fixture.client(), libraryFile: nil, openPicker: {},
                              useLibrary: { _ in }, dropPDF: { _ in })
        defer { store.close() }
        await store.load()
        try await eventually { store.library != nil }
        let file = fixture.root.appendingPathComponent("Invented parcels.bib")
        try (0..<320).map { "@book{p\($0), title = {Invented parcel \($0)}, year = {2025}}\n" }.joined()
            .write(to: file, atomically: true, encoding: .utf8)
        store.select(.library)
        store.drop([file])
        try await eventually { store.intake != nil && !store.busy }
        let review = try XCTUnwrap(store.intake)
        store.changeLibrary(.saveIntake(picks: review.rows.enumerated().map { index, row in
            IntakePick(choice: row.choices.first?.choice, index: UInt64(index))
        }, revision: review.revision))
        try await eventually { !store.busy && !store.libraryLoading && store.library?.total == 320 }
        XCTAssertEqual(store.libraryRows.count, 300)
        // A row that moves onto the next page while the library grows is shown once.
        XCTAssertEqual(HomeStore.appending(Array(store.libraryRows.suffix(2)), to: store.libraryRows).count, 300)

        store.selectAllLibraryItems()
        let clicked = try XCTUnwrap(store.libraryRows.first?.item)
        store.selectLibraryItems([clicked, store.libraryRows[1].item])
        try await eventually { !store.libraryLoading }
        XCTAssertEqual(store.chosen.count, 2)

        store.selectAllLibraryItems()
        try await eventually { !store.libraryLoading && store.chosen.count == 320 }
        XCTAssertEqual(Set(store.libraryRows.map(\.item)), Set(store.chosen.keys))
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

        let next = HomeStore(engine: fixture.client(), libraryFile: nil, openPicker: {},
                             useLibrary: { _ in }, dropPDF: { _ in })
        window.show(next)
        XCTAssertTrue(window.store === next)
        // Refilling the open window could stop Ibis, so another library gets its own in the same place.
        XCTAssertFalse(window.window === earlier)
        XCTAssertFalse(earlier.isVisible)
        XCTAssertEqual(window.window?.isVisible, true)
        XCTAssertEqual(next.section, .library)
        XCTAssertEqual(window.window?.frame, frame)
        XCTAssertNil(next.overview)
        try await eventually { next.overview != nil }
        XCTAssertNotEqual(next.overview?.path, old.path)
        // A dialog or file panel opened before the change can still answer to the earlier store.
        XCTAssertTrue(store.busy)
        store.refresh()
        store.undoReceipt()
        XCTAssertTrue(store.busy)
        XCTAssertEqual(try String(contentsOf: old, encoding: .utf8), untouched)
    }

    @MainActor
    func testLibraryDropWaitsForRunningJobAndKeepsItsDestination() async throws {
        let fixture = try Fixture()
        _ = try fixture.identifyDaemon()
        let engine = fixture.client()
        let held = EngineClient.HomeJobs.makeStream()
        let addition = HomeWork.libraryChange(change: .createCollection(name: "Invented Instruments"))
        var requests: [HomeStartRequest] = []
        let store = HomeStore(engine: engine, libraryFile: fixture.library, openPicker: {},
                              useLibrary: { _ in }, dropPDF: { _ in XCTFail("Expected a Library import") }, startHome: { request in
                                  requests.append(request)
                                  if request.work == addition { return held.stream }
                                  return try await engine.startHome(request)
                              })
        defer { store.close() }
        await store.load()
        store.changeLibrary(.createCollection(name: "Invented Instruments"))
        try await eventually { requests.count == 1 }
        store.drop([fixture.library])
        store.select(.addedByAi)
        XCTAssertEqual(requests.count, 1)

        held.continuation.yield(HomeJobState(cancellable: false, id: 42, openedDocument: nil,
                                            result: .libraryChanged(item: nil, message: "", undo: nil), running: false, status: ""))
        held.continuation.finish()
        try await eventually { requests.count == 2 && !store.busy }
        XCTAssertEqual(requests.last?.work, .libraryChange(change: .readIntake(paths: [fixture.library.path], target: nil, text: "")))
        XCTAssertEqual(store.section, .addedByAi)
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
        try await eventually { store.model != nil }

        store.didChooseDocument(manuscript)
        try await eventually(details: "Opening should check the document and render its bibliography.",
                             observed: store.messages[.thisDocument]) { !store.busy && store.bibliography != nil }
        XCTAssertEqual(requests, [.openDocument(path: manuscript.path),
                                  .reviewBibliography(items: store.shownItems, style: nil)])
        XCTAssertEqual(store.sidebarDocuments.first, manuscript)
        XCTAssertEqual(remembered, [manuscript])
        try await eventually { controller.window?.title == manuscript.lastPathComponent }

        requests.removeAll()
        store.shareShown()
        XCTAssertEqual(store.packSource, .document(path: manuscript.path))
        XCTAssertTrue(requests.isEmpty, "Sharing the checked document should not reopen it.")
        store.sharing = false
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
            if action.labelId == "home-fix-rename", let line = action.line {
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

    func testHomeJobsThroughTheDaemon() async throws {
        let fixture = try Fixture()
        _ = try fixture.identifyDaemon()
        let home = fixture.client()
        let model = try await home.requestHomeModel(.init(language: .enUS))
        XCTAssertEqual(model.sections.map(\.section), [.library, .thisDocument, .cited, .addedByAi])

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
                                  if request.work == .checkDocument(path: draft.path) { checks += 1 }
                                  return try await engine.startHome(request)
                              }, noteRecentDocument: { _ in })
        store.openAndCheck(draft)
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
        var checkLibrary: (() -> Void)?
        store.didShowAction = { action, perform in
            if case .checkLibrary = action.target, store.section == .cited { checkLibrary = perform }
        }
        defer { store.didShowAction = nil }
        let controller = HomeWindow(store: store, additions: nil, closed: {})
        controller.showWindow(nil)
        defer { controller.close() }
        try await eventually { store.model != nil }
        store.select(.cited)
        try await eventually(details: "The Cited view should show Check Library.") {
            checkLibrary != nil && !store.busy
        }
        try XCTUnwrap(checkLibrary)()
        try await eventually(details: "The library check should preview one DOI correction inline.",
                             observed: store.messages[.cited]) {
            !store.busy && store.inlineReview() != nil
        }

        let fixes = try XCTUnwrap(store.reports[.cited]?.fixes)
        XCTAssertNil(controller.window?.attachedSheet)
        let cancelled = try XCTUnwrap(store.inlineReview())
        XCTAssertEqual(cancelled.changes.presentation, .inline)
        store.cancelReview(cancelled)
        XCTAssertNil(store.reviewing)
        try XCTUnwrap(checkLibrary)()
        try await eventually { !store.busy && store.inlineReview() != nil }
        let review = try XCTUnwrap(store.inlineReview())
        store.applyReview(cancelled)
        XCTAssertFalse(store.busy)
        XCTAssertNotEqual(store.reports[.cited]?.fixes, fixes, "A new check makes a new offer.")
        store.applyReview(review)
        store.applyReview(review)
        try await eventually { store.receipt != nil && !store.busy }
        // Someone else changed the file, so Undo is refused. It stays, and works once the file is as Ibis left it.
        let corrected = try Data(contentsOf: library)
        try (corrected + Data("\n% A note by hand\n".utf8)).write(to: library)
        store.undoReceipt()
        try await eventually { store.messages[.cited] != nil && !store.busy }
        XCTAssertNotNil(store.receipt)
        try corrected.write(to: library)
        store.undoReceipt()
        try await eventually { store.receipt == nil && !store.busy }
    }

    func testFreeCopyFindingExposesItsLink() throws {
        let reply = Data("""
            {"outcome":"report","report":{"files":[],"findings":[
              {"kind":"free-copy","text":"A free copy of Invented Bridges",
               "action":{"help":"Open copy","label":"Open","label_id":"open",
                         "target":{"command":"open-link","url":"https://example.org/invented-bridges.pdf"}}}
            ],"message":"1 finding"}}
            """.utf8)
        guard case let .report(report) = try JSONDecoder().decode(HomeResult.self, from: reply) else {
            return XCTFail("Expected a Home report.")
        }
        let finding = try XCTUnwrap(report.findings.first)
        XCTAssertEqual(finding.kind, .freeCopy)
        XCTAssertEqual(finding.action?.target, .openLink(url: "https://example.org/invented-bridges.pdf"))
    }

    func testCitedGroupsADeliveryByDocumentAndHonorsTheHistorySwitch() async throws {
        let fixture = try Fixture()
        _ = try fixture.identifyDaemon()
        let picker = fixture.client()
        let home = fixture.client()
        let document = PickerHistoryDocument(identity: String(repeating: "a", count: 64), name: "Invented Draft.md")
        _ = try await picker.openWhenRead(PickerOpenRequest(
            app: "com.apple.TextEdit", appRun: nil, editor: nil, file: fixture.library.path, historyDocument: document,
            identity: nil, language: .enUS, presentation: nil, reload: nil, resume: nil, rowsFirst: nil, site: nil, summoned: nil
        ))
        let picked = try await picker.act(.type(query: "lanterns"))
        let preview = try XCTUnwrap(picked.screen.preview)
        let delivery = PickerDeliverRequest(contentHash: preview.contentHash,
                                            delivery: "0123456789abcdef0123456789abcdef",
                                            intent: .copy, refusal: nil, ticket: preview.ticket)
        // Acknowledge an invented copy without using the system pasteboard.
        _ = try await picker.deliver(delivery) { _ in 42 }
        let history = try await completed(.cited, on: home, fixture: fixture)
        guard case let .cited(groups, _, _)? = history.result else { return XCTFail(history.status) }
        let group = try XCTUnwrap(groups.first)
        XCTAssertEqual(group.app, "com.apple.textedit")
        XCTAssertTrue(group.title.contains(document.name))
        XCTAssertEqual(group.references.first?.title, "Invented lanterns of North Quay")
        let opening = try await completed(.citedSinceOpening, on: home, fixture: fixture)
        guard case let .cited(onlyThisRun, _, _)? = opening.result else { return XCTFail(opening.status) }
        XCTAssertEqual(onlyThisRun, groups)
        let recents = try await home.readSettings().recentCopies
        XCTAssertEqual(recents?.map(\.action.bibliography), [false, true])
        for copy in recents ?? [] {
            let result = try await home.systemAction(.init(action: .recent(copy: copy.action),
                                                           file: fixture.library.path, language: .enUS))
            guard case let .citation(content) = result else { return XCTFail("Expected a citation") }
            XCTAssertEqual(content.text, copy.action.bibliography ? preview.entry?.text : preview.text)
        }

        let settings = try Data(contentsOf: fixture.settings)
        var updated = try XCTUnwrap(JSONSerialization.jsonObject(with: settings) as? [String: Any])
        updated["recent_citations"] = false
        try JSONSerialization.data(withJSONObject: updated).write(to: fixture.settings, options: .atomic)
        let hidden = try await completed(.cited, on: home, fixture: fixture)
        guard case let .cited(groups, _, _)? = hidden.result else { return XCTFail(hidden.status) }
        XCTAssertTrue(groups.isEmpty)
        let hiddenOpening = try await completed(.citedSinceOpening, on: home, fixture: fixture)
        guard case let .cited(alsoHidden, _, _)? = hiddenOpening.result else { return XCTFail(hiddenOpening.status) }
        XCTAssertTrue(alsoHidden.isEmpty)
        await home.closeHome()
    }

    private func completed(_ work: HomeWork, on home: EngineClient, fixture: Fixture) async throws -> HomeJobState {
        try await home.runHome(HomeStartRequest(language: .enUS, libraryFile: fixture.library.path, work: work))
    }
}
