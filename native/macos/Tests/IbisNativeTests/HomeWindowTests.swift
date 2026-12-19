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
                              useLibrary: { _ in }, dropPDF: { _ in }, lookup: { _ in })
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
        // With no document open, the first section is the Library start page and says so.
        XCTAssertEqual(sections.first?.section, .thisDocument)
        let library = try XCTUnwrap(store.model?.words.library)
        try await eventually { window.title == library }
        XCTAssertTrue(store.select(index: sections.count - 2))
        try await eventually { window.title == sections[sections.count - 2].title }
        // Share opens its sheet with the chosen references, never an empty page.
        store.share([HomeReference(item: ItemRef(key: "vale2024lanterns", library: "fixture"), title: "Lanterns")])
        XCTAssertTrue(store.sharing)
        XCTAssertEqual(window.title, sections[sections.count - 2].title)
    }

    @MainActor
    func testOpeningACitationDocumentChecksOfflineAndKeepsASelectionOnFailure() async throws {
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
                              useLibrary: { _ in }, dropPDF: { _ in }, lookup: { _ in }, defaults: TestDefaults(),
                              startHome: { request in
                                  requests.append(request.work)
                                  return try await engine.startHome(request)
                              }, noteRecentDocument: { remembered.append($0) })
        let controller = HomeWindow(store: store, additions: nil, closed: {})
        controller.showWindow(nil)
        defer { controller.close() }
        try await eventually { store.model != nil }

        store.didChooseDocument(manuscript, forSharing: false)
        try await eventually(details: "Opening should check the document and render its bibliography.",
                             observed: store.messages[.thisDocument]) { !store.busy && store.bibliography != nil }
        XCTAssertEqual(requests, [.openDocument(path: manuscript.path),
                                  .reviewBibliography(items: store.shownItems, style: nil)])
        XCTAssertEqual(store.document?.path, manuscript.path)
        XCTAssertEqual(store.sidebarDocuments.first, manuscript)
        XCTAssertEqual(remembered, [manuscript])
        XCTAssertTrue(store.reports[.thisDocument]?.findings.contains { $0.text.contains("inventedMissing") } == true)
        try await eventually { controller.window?.title == manuscript.lastPathComponent }

        requests.removeAll()
        XCTAssertTrue(store.open(missing))
        try await eventually { !store.busy }
        XCTAssertEqual(requests, [.openDocument(path: missing.path)])
        XCTAssertEqual(store.document?.path, missing.path)
        XCTAssertNil(store.reports[.thisDocument])
        XCTAssertNil(store.bibliography)
        XCTAssertNotNil(store.messages[.thisDocument])
        try await eventually { controller.window?.title == missing.lastPathComponent }

        requests.removeAll()
        store.openAndCheck(manuscript)
        try await eventually { !store.busy && store.bibliography != nil }
        XCTAssertEqual(requests, [.chooseDocument(path: manuscript.path), .checkDocument(path: manuscript.path),
                                  .reviewBibliography(items: store.shownItems, style: nil)])

        requests.removeAll()
        store.sharing = true
        store.shareSource = .document
        store.didChooseDocument(manuscript, forSharing: true)
        try await eventually { !store.busy }
        XCTAssertEqual(requests, [.chooseDocument(path: manuscript.path)])
        XCTAssertEqual(store.document?.path, manuscript.path)
        XCTAssertNil(store.reports[.thisDocument])
    }

    @MainActor
    func testCancellingANormalOpenKeepsTheDocumentAlreadyShown() async throws {
        let fixture = try Fixture()
        let manuscript = fixture.root.appendingPathComponent("Cancelled.md")
        let document = HomeDocument(finishExtension: nil, name: manuscript.lastPathComponent, path: manuscript.path)
        let checking = HomeJobState(cancellable: true, id: 42, openedDocument: document, result: nil,
                                    running: true, status: "Checking citations…")
        let cancelled = HomeJobState(cancellable: false, id: checking.id, openedDocument: document, result: nil,
                                     running: false, status: "Cancelled.")
        var remembered: [URL] = []
        let store = HomeStore(engine: fixture.client(), libraryFile: fixture.library, openPicker: {},
                              useLibrary: { _ in }, dropPDF: { _ in }, lookup: { _ in }, defaults: TestDefaults(),
                              startHome: { request in
                                  XCTAssertEqual(request.work, .openDocument(path: manuscript.path))
                                  return checking
                              }, pollHome: { id, cancel in
                                  XCTAssertEqual(id, checking.id)
                                  return cancel ? cancelled : checking
                              }, noteRecentDocument: { remembered.append($0) })
        XCTAssertTrue(store.open(manuscript))
        try await eventually { store.job?.running == true }
        XCTAssertEqual(store.document, document)
        store.cancel()
        try await eventually { !store.busy }
        XCTAssertEqual(store.document, document)
        XCTAssertEqual(store.messages[.thisDocument], cancelled.status)
        XCTAssertEqual(remembered, [manuscript])
    }

    func testHomeJobsThroughTheDaemon() async throws {
        let fixture = try Fixture()
        _ = try fixture.identifyDaemon()
        let home = fixture.client()
        let model = try await home.homeModel(.enUS)
        XCTAssertEqual(model.sections.map(\.section), [.thisDocument, .cited, .addedByAi, .share])

        let manuscript = fixture.root.appendingPathComponent("Invented.md")
        try Data("Read [@vale2024lanterns] and [@inventedMissing].\n".utf8).write(to: manuscript)
        let job = try await completed(.checkDocument(path: manuscript.path), on: home, fixture: fixture)
        guard case let .report(report)? = job.result else {
            return XCTFail(job.status)
        }
        let finding = try XCTUnwrap(report.findings.first)
        XCTAssertEqual(finding.document, manuscript.path)
        XCTAssertEqual(finding.place?.line, 1)
        XCTAssertTrue(finding.text.contains("inventedMissing"))
        await home.closeHome()
    }

    @MainActor
    func testDocumentAddPreviewsOnlyItsFindingAndRechecksAfterApplyAndUndo() async throws {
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
                              useLibrary: { _ in }, dropPDF: { _ in }, lookup: { _ in }, defaults: TestDefaults(),
                              startHome: { request in
                                  if request.work == .checkDocument(path: draft.path) { checks += 1 }
                                  return try await engine.startHome(request)
                              }, noteRecentDocument: { _ in })
        store.openAndCheck(draft)
        try await eventually { !store.busy }
        let report = try XCTUnwrap(store.reports[.thisDocument])
        XCTAssertEqual(report.additions?.batch, false)
        let index = try XCTUnwrap(report.findings.firstIndex {
            if case .add? = $0.fix { return true }
            return false
        })
        store.fix(report.findings[index], at: index)
        try await eventually { !store.busy }
        let review = try XCTUnwrap(store.inlineReview(at: index))
        XCTAssertNil(store.inlineReview(at: index + 1))
        XCTAssertNil(store.inlineReview())
        XCTAssertNil(store.batchReview)
        XCTAssertEqual(try Data(contentsOf: refs), original)
        store.applyReview(review)
        try await eventually { !store.busy }
        XCTAssertEqual(checks, 2)
        XCTAssertEqual(store.receipt?.document, draft.path)
        XCTAssertTrue(try String(contentsOf: refs, encoding: .utf8).contains("{vale2026lantern,"))
        store.undoReceipt()
        try await eventually { !store.busy }
        XCTAssertEqual(checks, 3)
        XCTAssertEqual(try Data(contentsOf: refs), original)
        XCTAssertEqual(try Data(contentsOf: draft), manuscript)
    }

    @MainActor
    func testCheckLibraryButtonReviewsOfflineFixesAndCanUndoThem() async throws {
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
                              useLibrary: { _ in }, dropPDF: { _ in }, lookup: { _ in })
        var showedCheckLibrary = false
        store.didShowCheckLibrary = { showedCheckLibrary = true }
        let controller = HomeWindow(store: store, additions: nil, closed: {})
        controller.showWindow(nil)
        defer { controller.close() }
        try await eventually { store.model != nil }
        store.select(.cited)
        try await eventually(details: "The Cited view should show Check Library.") {
            showedCheckLibrary && !store.busy
        }
        store.checkLibrary()
        try await eventually(details: "The library check should preview one DOI correction inline.",
                             observed: store.messages[.cited]) {
            !store.busy && store.inlineReview() != nil
        }

        let report = try XCTUnwrap(store.reports[.cited])
        XCTAssertTrue(report.findings.contains { $0.kind == .identifier && $0.text.contains("not-a-doi") })
        XCTAssertNotNil(report.note)
        XCTAssertNil(controller.window?.attachedSheet)
        let cancelled = try XCTUnwrap(store.inlineReview())
        XCTAssertEqual(cancelled.changes.presentation, .inline)
        store.cancelReview(cancelled)
        XCTAssertNil(store.reviewing)
        store.checkLibrary()
        try await eventually { !store.busy && store.inlineReview() != nil }
        let review = try XCTUnwrap(store.inlineReview())
        store.applyReview(cancelled)
        XCTAssertFalse(store.busy)
        XCTAssertEqual(review.request,
                       .fix(apply: review.changes.confirm, capitals: nil, documents: nil, files: nil, journals: nil, keys: nil,
                            path: library.path, pdfs: nil, set: report.fixes, sort: nil))
        XCTAssertEqual(try Data(contentsOf: library), original)
        store.applyReview(review)
        store.applyReview(review)
        try await eventually { store.receipt != nil && !store.busy }
        let applied = try String(contentsOf: library, encoding: .utf8)
        XCTAssertTrue(applied.contains("{10.5555/Bridges}"))
        store.undoReceipt()
        try await eventually { store.receipt == nil && !store.busy }
        XCTAssertEqual(try Data(contentsOf: library), original)
    }

    func testFreeCopyFindingExposesItsLink() throws {
        let reply = Data("""
            {"outcome":"report","report":{"files":[],"findings":[
              {"kind":"free-copy","document":"","text":"A free copy of Invented Bridges",
               "link":"https://example.org/invented-bridges.pdf"}
            ],"message":"1 finding"}}
            """.utf8)
        guard case let .report(report) = try JSONDecoder().decode(HomeResult.self, from: reply) else {
            return XCTFail("Expected a Home report.")
        }
        let finding = try XCTUnwrap(report.findings.first)
        XCTAssertEqual(finding.freeCopyURL?.absoluteString, "https://example.org/invented-bridges.pdf")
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
                                            intent: .copy, ticket: preview.ticket)
        // Acknowledge an invented copy without using the system pasteboard.
        _ = try await picker.deliver(delivery) { _ in 42 }
        let history = try await completed(.cited, on: home, fixture: fixture)
        guard case let .cited(groups, _)? = history.result else { return XCTFail(history.status) }
        let group = try XCTUnwrap(groups.first)
        XCTAssertEqual(group.app, "com.apple.textedit")
        XCTAssertTrue(group.title.contains(document.name))
        XCTAssertEqual(group.references.first?.title, "Invented lanterns of North Quay")
        let opening = try await completed(.citedSinceOpening, on: home, fixture: fixture)
        guard case let .cited(onlyThisRun, _)? = opening.result else { return XCTFail(opening.status) }
        XCTAssertEqual(onlyThisRun, groups)
        let recents = try await home.readSettings().recentCopies
        XCTAssertEqual(recents?.map(\.bibliography), [false, true])
        for copy in recents ?? [] {
            let result = try await home.systemAction(.init(action: .recent(bibliography: copy.bibliography, id: copy.id),
                                                           file: fixture.library.path, language: .enUS))
            guard case let .citation(content) = result else { return XCTFail("Expected a citation") }
            XCTAssertEqual(content.text, copy.bibliography ? preview.entry?.text : preview.text)
        }

        let settings = try Data(contentsOf: fixture.settings)
        var updated = try XCTUnwrap(JSONSerialization.jsonObject(with: settings) as? [String: Any])
        updated["recent_citations"] = false
        try JSONSerialization.data(withJSONObject: updated).write(to: fixture.settings, options: .atomic)
        let hidden = try await completed(.cited, on: home, fixture: fixture)
        guard case let .cited(groups, _)? = hidden.result else { return XCTFail(hidden.status) }
        XCTAssertTrue(groups.isEmpty)
        let hiddenOpening = try await completed(.citedSinceOpening, on: home, fixture: fixture)
        guard case let .cited(alsoHidden, _)? = hiddenOpening.result else { return XCTFail(hiddenOpening.status) }
        XCTAssertTrue(alsoHidden.isEmpty)
        await home.closeHome()
    }

    private func completed(_ work: HomeWork, on home: EngineClient, fixture: Fixture) async throws -> HomeJobState {
        let start = try await home.startHome(HomeStartRequest(
            language: .enUS, libraryFile: fixture.library.path, work: work
        ))
        var job = start
        let deadline = ContinuousClock.now + .seconds(5)
        while job.running && ContinuousClock.now < deadline {
            try await Task.sleep(for: .milliseconds(10))
            job = try await home.homeJob(job.id, cancel: false)
        }
        return job
    }
}
