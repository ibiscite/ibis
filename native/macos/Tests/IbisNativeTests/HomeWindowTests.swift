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
        try await eventually { window.title == sections.first?.title }
        XCTAssertTrue(store.select(index: sections.count - 2))
        try await eventually { window.title == sections[sections.count - 2].title }
        // Share opens its sheet with the chosen references, never an empty page.
        store.share([HomeReference(item: ItemRef(key: "vale2024lanterns", library: "fixture"), title: "Lanterns")])
        XCTAssertTrue(store.sharing)
        XCTAssertEqual(window.title, sections[sections.count - 2].title)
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

    func testCitedGroupsADeliveryByDocumentAndHonorsTheHistorySwitch() async throws {
        let fixture = try Fixture()
        _ = try fixture.identifyDaemon()
        let picker = fixture.client()
        let home = fixture.client()
        let document = PickerHistoryDocument(identity: String(repeating: "a", count: 64), name: "Invented Draft.md")
        _ = try await picker.open(PickerOpenRequest(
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
        let recents = try await home.readSettings().recentPickerCitations
        XCTAssertEqual(recents?.first?.text, preview.text)
        XCTAssertEqual(try XCTUnwrap(recents?.first?.bibliography), preview.entry?.text)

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
