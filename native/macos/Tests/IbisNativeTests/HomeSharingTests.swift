import UniformTypeIdentifiers
import XCTest
@testable import IbisNative

@MainActor
final class HomeSharingTests: XCTestCase {
    private func choose(_ name: String, in home: HomeStore) async throws {
        let card = try XCTUnwrap(home.card)
        let row = try XCTUnwrap(card.rows.first { $0.choice?.options.contains(name) == true })
        let index = try XCTUnwrap(row.choice?.options.firstIndex(of: name))
        home.answer(.choose(option: UInt64(index), row: row.id), revision: card.base)
        try await eventually { !home.busy }
        XCTAssertEqual(home.card?.base, card.base)
        XCTAssertNotEqual(home.card?.revision, card.revision)
    }

    private func preview(_ home: HomeStore) throws -> CardPreview {
        try XCTUnwrap(home.card?.rows.compactMap(\.preview).first, home.messages[.library] ?? "")
    }

    func testShareShownAndSelectionKeepTheReviewedFilesOnThisConnection() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let home = try await store(in: fixture)
        home.showingSheet = false
        home.share([], asDraft: true)
        XCTAssertFalse(home.showingSheet)
        home.shareShown()
        try await eventually { !home.busy }
        let whole = try XCTUnwrap(home.card)
        XCTAssertTrue(try preview(home).selectable)
        home.showingSheet = false
        let first = try XCTUnwrap(home.libraryRows.first?.item)
        home.selectLibraryItems([first])
        try await eventually { !home.libraryLoading }
        home.shareShown()
        try await eventually { !home.busy }
        let card = try XCTUnwrap(home.card)
        XCTAssertNotEqual(card.base, whole.base)
        XCTAssertTrue(card.buttons.contains { $0.role == .extra })
        let file = try await home.reviewedFile(preview(home), revision: card.revision)
        XCTAssertEqual((file.filename as NSString).pathExtension, "rtf")
        XCTAssertNotNil(try preview(home).styled)
        let drag = home.shareFileDrag(try preview(home), revision: card.revision)
        let other = HomeStore(engine: fixture.client(), libraryFile: fixture.library, openPicker: {},
                              useLibrary: { _ in }, dropPDF: { _ in })
        other.replace(home)
        XCTAssertNil(home.card)
        await refused(drag)
    }

    func testLastChoiceWinsAndStalePressCannotDeliver() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let home = try await store(in: fixture)
        let first = try XCTUnwrap(home.card)
        let row = try XCTUnwrap(first.rows.first { $0.choice?.options.contains("Pack") == true })
        for name in ["Pack", "Reference File", "Pack"] {
            let index = try XCTUnwrap(row.choice?.options.firstIndex(of: name))
            home.answer(.choose(option: UInt64(index), row: row.id), revision: first.base)
        }
        try await eventually { !home.busy }
        let pack = try preview(home)
        XCTAssertTrue(pack.cloud)
        home.answer(.press(button: .main, file: nil), revision: first.revision)
        XCTAssertFalse(home.busy)
        let file = try await home.reviewedFile(pack, revision: XCTUnwrap(home.card?.revision))
        XCTAssertEqual(try Data(contentsOf: URL(fileURLWithPath: file.path)).prefix(2), Data("PK".utf8))
    }

    func testExclusionsWithholdDragAndSaveUntilAcknowledged() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let home = try await store(in: fixture)
        try await choose("Pack", in: home)
        let card = try XCTUnwrap(home.card)
        home.answer(.set(on: true, row: "pdfs"), revision: card.base)
        try await eventually { !home.busy }
        XCTAssertNil(try preview(home).save)
        XCTAssertNil(try preview(home).filename)
        XCTAssertEqual(home.card?.buttons.first { $0.role == .main }?.explicit, true)
        home.answer(.press(button: .main, file: nil), revision: try XCTUnwrap(home.card?.revision))
        try await eventually { !home.busy }
        XCTAssertNotNil(try preview(home).save)
    }

    func testCloudAndFolderSavesUseFreeNamesAndNeverOverwrite() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let home = try await store(in: fixture)
        try await choose("Pack", in: home)
        let card = try XCTUnwrap(home.card)
        let cloud = HomeCloudFolder(name: "Invented Cloud", path: fixture.root.path, service: .other)
        let pack = try preview(home)
        let first = try await home.shareLink(pack, in: cloud, revision: card.revision)
        let original = Data("Invented contents".utf8)
        try original.write(to: first)
        let second = try await home.shareLink(pack, in: cloud, revision: card.revision)
        XCTAssertNotEqual(first, second)
        XCTAssertEqual(try Data(contentsOf: second).prefix(2), Data("PK".utf8))
        let staged = try await home.reviewedFile(pack, revision: card.revision)
        do {
            _ = try await home.checkShareFile(staged, revision: card.revision, destination: first)
            XCTFail("Replaced without confirmation")
        } catch {}
        XCTAssertEqual(try Data(contentsOf: first), original)
        home.answer(.set(on: true, row: "folder"), revision: card.base)
        try await eventually { !home.busy }
        let folder = try preview(home)
        XCTAssertTrue(folder.folder)
        let revision = try XCTUnwrap(home.card?.revision)
        let a = try await home.shareLink(folder, in: cloud, revision: revision)
        let b = try await home.shareLink(folder, in: cloud, revision: revision)
        XCTAssertNotEqual(a, b)
        XCTAssertTrue(try a.resourceValues(forKeys: [.isDirectoryKey]).isDirectory == true)
    }

    func testChangedDocumentStopsAnAlreadyStartedDragAndSave() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let home = HomeStore(engine: fixture.client(), libraryFile: fixture.library, openPicker: {},
                             useLibrary: { _ in }, dropPDF: { _ in }, noteRecentDocument: { _ in })
        await home.load()
        let paper = fixture.root.appendingPathComponent("Field Notes.md")
        try Data("Read [@vale2024lanterns].".utf8).write(to: paper)
        XCTAssertTrue(home.open(paper))
        try await eventually { !home.busy && home.bibliography != nil }
        home.shareShown()
        try await eventually { !home.busy }
        try await choose("Pack", in: home)
        let revision = try XCTUnwrap(home.card?.revision)
        let pack = try preview(home)
        let file = try await home.reviewedFile(pack, revision: revision)
        let drag = home.shareFileDrag(pack, revision: revision)
        try Data("Edited [@fen2023bridges].".utf8).write(to: paper)
        await refused(drag)
        await withCheckedContinuation { (continuation: CheckedContinuation<Void, Never>) in
            drag.loadFileRepresentation(forTypeIdentifier: UTType.zip.identifier) { url, error in
                XCTAssertNil(url)
                XCTAssertNotNil(error)
                continuation.resume()
            }
        }
        do {
            _ = try await home.checkShareFile(file, revision: revision, folder: fixture.root)
            XCTFail("Accepted a changed document")
        } catch {}
    }

    private func refused(_ drag: NSItemProvider) async {
        await withCheckedContinuation { (continuation: CheckedContinuation<Void, Never>) in
            drag.loadDataRepresentation(forTypeIdentifier: UTType.fileURL.identifier) { data, error in
                XCTAssertNil(data)
                XCTAssertNotNil(error)
                continuation.resume()
            }
        }
    }

    private func store(in fixture: Fixture) async throws -> HomeStore {
        let picker = fixture.client()
        let opening = try await picker.openWhenRead(fixture.opening)
        let scene = try await picker.find("invented", in: opening.revision)
        let row = try XCTUnwrap(scene.sections.flatMap(\.rows).first)
        let home = HomeStore(engine: fixture.client(), libraryFile: fixture.library, openPicker: {},
                             useLibrary: { _ in }, dropPDF: { _ in })
        await home.load()
        try await eventually { !home.busy && !home.libraryLoading && !home.libraryRows.isEmpty }
        home.share([row.id])
        try await eventually { !home.busy && home.card != nil }
        return home
    }
}
