import XCTest
@testable import IbisNative

final class HomeSharingTests: XCTestCase {
    @MainActor
    func testShareAsLinkWritesUniqueZIPsAndSharesTheSavedFile() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let home = try await store(in: fixture)
        let words = try XCTUnwrap(home.model?.words)
        let cloud = fixture.root.appendingPathComponent("Invented Cloud", isDirectory: true)
        let packs = cloud.appendingPathComponent("Ibis Packs", isDirectory: true)
        try FileManager.default.createDirectory(at: packs, withIntermediateDirectories: true)
        let original = packs.appendingPathComponent(words.referencesFilename + ".zip")
        let originalContents = Data("An earlier invented pack".utf8)
        try originalContents.write(to: original)
        let folder = HomeCloudFolder(name: "Invented Cloud", path: cloud.path, service: .other)

        home.preparePack()
        try await eventually { !home.busy }
        let staged = try XCTUnwrap(home.reviewedPack, home.packMessage ?? "")
        var shared: [URL] = []
        for suffix in [2, 3] {
            home.shareLink(in: folder) { shared.append($0) }
            try await eventually { !home.busy }
            let file = try XCTUnwrap(shared.last, home.packMessage ?? "")
            XCTAssertEqual(file.path, packs.appendingPathComponent("\(words.referencesFilename) \(suffix).zip").path)
            XCTAssertEqual(try Data(contentsOf: file), try Data(contentsOf: URL(fileURLWithPath: staged.path)))
            XCTAssertEqual(try Data(contentsOf: file).prefix(2), Data("PK".utf8))
        }
        XCTAssertEqual(shared.count, 2)
        XCTAssertEqual(try Data(contentsOf: original), originalContents)
    }

    @MainActor
    func testZenodoEntryStaysInKeychainAndOnlyTheUploadGetsTheToken() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let tokens = TestKeychain()
        let token = "invented-deposit-token"
        let engine = fixture.client()
        let draft = "https://zenodo.org/deposit/42"
        var requests: [HomeStartRequest] = []
        var openedSettings = false
        let home = try await store(in: fixture, engine: engine, tokens: tokens, openSettings: { openedSettings = true }) { request in
            requests.append(request)
            if case .upload = request.work {
                let report = HomeReport(batch: nil, citations: nil, files: ["Reading list.html"], findings: [], fixes: nil, fixesFile: nil, link: draft,
                                        message: "Made an invented draft.", note: nil, projectAppend: nil, saved: nil, tools: nil, undo: nil)
                return EngineClient.HomeJobs { continuation in
                    continuation.yield(HomeJobState(cancellable: false, id: 42, openedDocument: nil,
                                                     result: .report(report: report), running: false, status: ""))
                    continuation.finish()
                }
            }
            return try await engine.startHome(request)
        }

        home.preparePack()
        try await eventually { !home.busy }
        XCTAssertNotNil(home.reviewedPack, home.packMessage ?? "")
        XCTAssertFalse(home.includeAttachments)
        XCTAssertFalse(home.includeReferenceFiles)
        home.uploadToZenodo()
        XCTAssertTrue(openedSettings)
        XCTAssertEqual(requests.count, 1)
        var entry = " \(token)\n"
        try ZenodoSettings.saveEntry(&entry, in: tokens)
        XCTAssertTrue(entry.isEmpty)
        XCTAssertTrue(tokens.containsToken())
        XCTAssertEqual(tokens.saved, token)

        XCTAssertEqual(tokens.reads, 1)
        XCTAssertFalse(home.includeZenodoAttachments)
        home.uploadToZenodo()
        try await eventually { !home.busy }
        XCTAssertEqual(tokens.reads, 2)
        XCTAssertEqual(requests.count, 2)

        let local = try JSONEncoder().encode(XCTUnwrap(requests.first))
        XCTAssertFalse(String(decoding: local, as: UTF8.self).contains(token))
        let upload = try XCTUnwrap(requests.last)
        guard case let .upload(_, pdfs, _, _, _, _, .zenodo(sandbox, sent)) = upload.work else {
            return XCTFail("Expected a Zenodo upload.")
        }
        XCTAssertFalse(pdfs)
        XCTAssertNil(sandbox)
        XCTAssertEqual(sent, token)
        let report = try XCTUnwrap(home.uploadReport)
        XCTAssertEqual(report.link, draft)
        XCTAssertFalse(home.needsPackPreview, "A new preview would replace the upload link.")
        XCTAssertFalse(String(decoding: try JSONEncoder().encode(report), as: UTF8.self).contains(token))

        home.includeZenodoAttachments = true
        home.sharing = false
        XCTAssertFalse(home.includeZenodoAttachments)
    }

    @MainActor
    func testStagedPackSurvivesChangingOptionsAndClosingShare() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let home = try await store(in: fixture)
        home.preparePack()
        try await eventually { !home.busy }
        let first = try XCTUnwrap(home.reviewedPack)
        let url = URL(fileURLWithPath: first.path)
        let contents = try Data(contentsOf: url)
        home.numbered = true
        XCTAssertNil(home.handoffPack)
        home.preparePack()
        try await eventually { !home.busy }
        XCTAssertNotEqual(try XCTUnwrap(home.reviewedPack).path, first.path)
        home.sharing = false
        XCTAssertEqual(try Data(contentsOf: url), contents)
        home.shareShown()
        XCTAssertFalse(home.numbered)
        XCTAssertFalse(home.includeAttachments)
    }

    @MainActor
    private func store(in fixture: Fixture, engine: EngineClient? = nil, tokens: TestKeychain = TestKeychain(),
                       openSettings: @escaping () -> Void = {},
                       start: ((HomeStartRequest) async throws -> EngineClient.HomeJobs)? = nil) async throws -> HomeStore {
        let picker = PickerStore(engine: fixture.client(), file: fixture.library, writeCitation: { _ in 0 })
        picker.present(app: nil)
        defer { picker.dismiss() }
        try await eventually { picker.libraryReady }
        picker.type("invented")
        try await eventually { picker.settled && !picker.rows.isEmpty }
        let row = try XCTUnwrap(picker.rows.first)
        let home = HomeStore(engine: engine ?? fixture.client(), libraryFile: fixture.library, openPicker: {},
                             useLibrary: { _ in }, dropPDF: { _ in }, lookup: { _ in }, openZenodoSettings: openSettings,
                             zenodoTokens: tokens, startHome: start)
        await home.load()
        home.share([HomeReference(item: row.id, title: row.title)])
        return home
    }

    private final class TestKeychain: ZenodoTokenStore {
        private(set) var saved: String?
        private(set) var reads = 0
        func containsToken() -> Bool { saved != nil }
        func readToken() -> String? {
            reads += 1
            return saved
        }
        func saveToken(_ token: String) { saved = token }
        func removeToken() { saved = nil }
    }
}
