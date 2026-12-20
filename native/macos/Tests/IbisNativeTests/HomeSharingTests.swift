import XCTest
@testable import IbisNative

final class HomeSharingTests: XCTestCase {
    @MainActor
    func testPackIncludesAndNumbersNonPDFAttachments() async throws {
        let fixture = try Fixture()
        let library = fixture.root.appendingPathComponent("Invented Attachments.bib")
        try """
        @book{lanterns,
          title={Invented lanterns}, author={Vale, Mira}, year={2024},
          file={Field notes:notes.txt:text/plain}
        }
        """.write(to: library, atomically: true, encoding: .utf8)
        try "Invented field notes".write(to: fixture.root.appendingPathComponent("notes.txt"),
                                        atomically: true, encoding: .utf8)
        try fixture.identifyDaemon()
        let picker = PickerStore(engine: fixture.client(), file: library, writeCitation: { _ in 0 })
        picker.present(app: nil)
        defer { picker.dismiss() }
        try await eventually { picker.libraryReady }
        picker.type("Invented lanterns")
        try await eventually { picker.settled && picker.rows.contains { $0.title == "Invented lanterns" } }
        let item = try XCTUnwrap(picker.rows.first(where: { $0.title == "Invented lanterns" })?.id)
        let home = HomeStore(engine: fixture.client(), libraryFile: library, openPicker: {},
                             useLibrary: { _ in }, dropPDF: { _ in }, lookup: { _ in }, defaults: TestDefaults())
        await home.load()
        home.share([HomeReference(item: item, title: "Invented lanterns")])
        XCTAssertTrue(home.needsPackPreview)
        home.pack(save: false)
        try await eventually { !home.busy }
        XCTAssertTrue(home.packSummary?.contains("1 reference · 1 attachment") == true, home.packSummary ?? "")
        XCTAssertFalse(home.needsPackPreview)
        let original = try XCTUnwrap(home.reports[.share]?.files.first { $0.hasPrefix("Attachments/") },
                                     home.messages[.share] ?? "")
        XCTAssertTrue(original.hasSuffix(".txt"))

        home.numbered = true
        XCTAssertNil(home.reports[.share])
        home.packFolder = true
        let folder = fixture.root.appendingPathComponent("Invented Pack", isDirectory: true)
        home.savePack(to: folder)
        try await eventually { !home.busy }
        let numbered = original.replacingOccurrences(of: "Attachments/", with: "Attachments/01 ")
        XCTAssertEqual(home.reports[.share]?.saved, folder.path, home.messages[.share] ?? "")
        XCTAssertTrue(home.reports[.share]?.files.contains(numbered) == true)
        XCTAssertEqual(try String(contentsOf: folder.appendingPathComponent(numbered), encoding: .utf8),
                       "Invented field notes")

        home.includeAttachments = false
        XCTAssertNil(home.packSummary)
        XCTAssertTrue(home.needsPackPreview)
        home.pack(save: false)
        try await eventually { !home.busy }
        XCTAssertTrue(home.packSummary?.contains("0 attachments") == true, home.packSummary ?? "")
        let report = try XCTUnwrap(home.reports[.share])
        XCTAssertFalse(report.files.contains { $0.hasPrefix("Attachments/") })
    }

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

        home.packFolder = true
        var shared: [URL] = []
        for suffix in [2, 3] {
            home.shareLink(in: folder) { shared.append($0) }
            try await eventually { !home.busy }
            let file = try XCTUnwrap(shared.last, home.messages[.share] ?? "")
            XCTAssertEqual(file.path, packs.appendingPathComponent("\(words.referencesFilename) \(suffix).zip").path)
            XCTAssertEqual(home.reports[.share]?.saved, file.path)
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
                let report = HomeReport(additions: nil, citations: nil, files: ["Reading list.html"], findings: [], fixes: nil, fixesFile: nil, link: draft,
                                        message: "Made an invented draft.", note: nil, projectAppend: nil, saved: nil, undo: nil)
                return EngineClient.HomeJobs { continuation in
                    continuation.yield(HomeJobState(cancellable: false, id: 42, openedDocument: nil,
                                                     result: .report(report: report), running: false, status: ""))
                    continuation.finish()
                }
            }
            return try await engine.startHome(request)
        }

        home.uploadToZenodo()
        XCTAssertTrue(openedSettings)
        XCTAssertTrue(requests.isEmpty)
        var entry = " \(token)\n"
        try ZenodoSettings.saveEntry(&entry, in: tokens)
        XCTAssertTrue(entry.isEmpty)
        XCTAssertTrue(tokens.containsToken())
        XCTAssertEqual(tokens.saved, token)

        home.pack(save: false)
        try await eventually { !home.busy }
        XCTAssertNotNil(home.reports[.share], home.messages[.share] ?? "")
        XCTAssertEqual(tokens.reads, 1)
        XCTAssertTrue(home.includeAttachments)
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
        let report = try XCTUnwrap(home.reports[.share])
        XCTAssertEqual(report.link, draft)
        XCTAssertFalse(home.needsPackPreview, "A new preview would replace the upload link.")
        XCTAssertFalse(String(decoding: try JSONEncoder().encode(report), as: UTF8.self).contains(token))

        home.includeZenodoAttachments = true
        home.sharing = false
        XCTAssertFalse(home.includeZenodoAttachments)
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
                             defaults: TestDefaults(), zenodoTokens: tokens, startHome: start)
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
