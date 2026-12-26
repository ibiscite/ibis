import XCTest
@testable import IbisNative

final class HomeSharingTests: XCTestCase {
    func testConfirmedArchiveReplacesOnlyAFile() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        let archive = root.appendingPathComponent("新しい pack.zip")
        let destination = root.appendingPathComponent("old pack.zip")
        let folder = root.appendingPathComponent("folder")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: false)
        try Data("new".utf8).write(to: archive)
        try Data("old".utf8).write(to: destination)
        XCTAssertThrowsError(try HomeStore.copyPack(folder, to: destination))
        XCTAssertThrowsError(try HomeStore.copyPack(archive, to: folder))
        XCTAssertEqual(try Data(contentsOf: destination), Data("old".utf8))
        try HomeStore.copyPack(archive, to: destination)
        XCTAssertEqual(try Data(contentsOf: destination), Data("new".utf8))
        XCTAssertEqual(try Data(contentsOf: archive), Data("new".utf8))
    }

    @MainActor
    func testLibraryShareUsesChosenOrShownRows() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let home = try await store(in: fixture)
        home.sharing = false
        home.share([], asDraft: true)
        XCTAssertFalse(home.sharing)
        try await eventually { !home.libraryLoading && !home.libraryRows.isEmpty }
        let items = home.libraryRows.map(\.item)
        home.shareShown()
        XCTAssertEqual(home.packSource, .selection(items: items))
        home.sharing = false
        let first = try XCTUnwrap(items.first)
        home.selectLibraryItems([first])
        try await eventually { !home.libraryLoading }
        home.shareShown()
        XCTAssertEqual(home.packSource, .selection(items: [first]))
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

        home.preparePack()
        try await eventually { !home.busy }
        let staged = try XCTUnwrap(home.handoffPack, home.packMessage ?? "")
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
    func testStagedPackSurvivesChangingOptionsAndClosingShare() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let home = try await store(in: fixture)
        home.preparePack()
        try await eventually { !home.busy }
        let first = try XCTUnwrap(home.handoffPack)
        let url = URL(fileURLWithPath: first.path)
        let contents = try Data(contentsOf: url)
        home.numbered = true
        XCTAssertNil(home.handoffPack)
        home.preparePack()
        try await eventually { !home.busy }
        XCTAssertNotEqual(try XCTUnwrap(home.handoffPack).path, first.path)
        home.sharing = false
        XCTAssertEqual(try Data(contentsOf: url), contents)
        home.shareShown()
        XCTAssertFalse(home.numbered)
        XCTAssertFalse(home.includeAttachments)
    }

    @MainActor
    func testUploadRequiresTheReviewedOfferAndSendsOnlyItsConfirmation() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let home = try await store(in: fixture)
        home.preparePack()
        try await eventually { !home.busy }
        let pack = try XCTUnwrap(home.handoffPack)
        let offer = HomeUploadOffer(confirmation: "invented-confirmation", destination: "Zenodo",
                                    label: "Upload", review: "Invented draft")
        XCTAssertFalse(pack.uploads.contains(offer))
        XCTAssertNil(home.uploadConfirmation(for: offer))
        home.upload(offer)
        XCTAssertFalse(home.busy)
        let data = try JSONEncoder().encode(HomeWork.upload(confirmation: "invented-confirmation"))
        let request = try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [String: String])
        XCTAssertEqual(request, ["action": "upload", "confirmation": "invented-confirmation"])
    }

    @MainActor
    private func store(in fixture: Fixture) async throws -> HomeStore {
        let picker = PickerStore(engine: fixture.client(), file: fixture.library, writeCitation: { _ in 0 })
        picker.present(app: nil)
        defer { picker.dismiss() }
        try await eventually { picker.libraryReady }
        picker.type("invented")
        try await eventually { picker.settled && !picker.rows.isEmpty }
        let row = try XCTUnwrap(picker.rows.first)
        let home = HomeStore(engine: fixture.client(), libraryFile: fixture.library, openPicker: {},
                             useLibrary: { _ in }, dropPDF: { _ in })
        await home.load()
        home.share([row.id])
        return home
    }
}
