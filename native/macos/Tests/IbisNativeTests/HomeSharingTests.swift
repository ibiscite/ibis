import UniformTypeIdentifiers
import XCTest
@testable import IbisNative

final class HomeSharingTests: XCTestCase {
    @MainActor
    func testLibraryShareUsesChosenRowsOrTheWholeShownList() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let home = try await store(in: fixture)
        home.sharing = nil
        home.share([], asDraft: true)
        XCTAssertNil(home.sharing)
        try await eventually { !home.busy && !home.libraryLoading && !home.libraryRows.isEmpty }
        let items = home.libraryRows.map(\.item)
        home.shareShown()
        XCTAssertEqual(home.sharing?.source, .shown(query: try XCTUnwrap(home.library?.query)))
        try await eventually { !home.busy }
        XCTAssertNotNil(home.sharing?.ready, home.sharing?.problem ?? "")
        home.sharing = nil
        let first = try XCTUnwrap(items.first)
        home.selectLibraryItems([first])
        try await eventually { !home.libraryLoading }
        home.shareShown()
        XCTAssertEqual(home.sharing?.source, .selection(items: [first]))
    }

    @MainActor
    func testSwitchingLibrariesRetiresAWholeListDrag() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let home = try await store(in: fixture)
        try await eventually { !home.busy && !home.libraryLoading && !home.libraryRows.isEmpty }
        home.sharing = nil
        home.shareShown()
        try await eventually { !home.busy }
        let sheet = try XCTUnwrap(home.sharing)
        XCTAssertEqual(sheet.source, .shown(query: try XCTUnwrap(home.library?.query)))
        let file = try XCTUnwrap(sheet.ready?.files.first, sheet.problem ?? "")
        let drag = home.shareFileDrag(file, sheet: sheet.id)
        XCTAssertTrue(drag.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier))

        let other = fixture.root.appendingPathComponent("Other.bib")
        try Data("@book{other,title={Invented tide}}".utf8).write(to: other)
        let next = HomeStore(engine: fixture.client(), libraryFile: other, openPicker: {},
                             useLibrary: { _ in }, dropPDF: { _ in })
        next.replace(home)
        XCTAssertNil(home.sharing)
        XCTAssertNil(next.sharing)
        await withCheckedContinuation { (continuation: CheckedContinuation<Void, Never>) in
            drag.loadDataRepresentation(forTypeIdentifier: UTType.fileURL.identifier) { data, error in
                XCTAssertNil(data)
                XCTAssertNotNil(error)
                continuation.resume()
            }
        }
    }

    @MainActor
    func testTheSheetOpensOnABibliographyAndHandsOverWhatItShows() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let home = try await store(in: fixture)
        try await eventually { !home.busy }
        let sharing = try XCTUnwrap(home.sharing), share = try XCTUnwrap(sharing.share, sharing.problem ?? "")
        XCTAssertEqual(sharing.way, .bibliography)
        XCTAssertEqual(share.main, .copy)
        let handoff = try XCTUnwrap(sharing.ready)
        XCTAssertTrue(try XCTUnwrap(handoff.text).contains(try XCTUnwrap(share.preview.first)))
        XCTAssertEqual(SharePreview.lines(share).map { String($0.characters) }, share.preview)
        let shared = try XCTUnwrap(HomeStore.shareItems(handoff, as: .bibliography).first as? NSAttributedString)
        XCTAssertTrue(shared.string.contains(try XCTUnwrap(share.preview.first)))
        XCTAssertEqual(handoff.files.map { ($0.filename as NSString).pathExtension }, ["rtf", "html", "md", "txt"])
        home.chooseShare { $0.way = .referenceFile }
        XCTAssertNil(home.sharing?.ready, "Nothing goes out while the preview shows an earlier choice.")
        try await eventually { !home.busy }
        let file = try XCTUnwrap(home.sharing?.ready?.files.first)
        XCTAssertEqual(home.sharing?.share?.main, .save)
        XCTAssertEqual(HomeStore.shareItems(try XCTUnwrap(home.sharing?.ready), as: .referenceFile) as? [URL],
                       [URL(fileURLWithPath: file.path)])
        XCTAssertEqual(try String(contentsOfFile: file.path, encoding: .utf8), home.sharing?.ready?.text)
        // The style chosen before is still there after a kind that has none.
        XCTAssertNotNil(home.sharing?.style)
        let drag = home.shareFileDrag(file, sheet: try XCTUnwrap(home.sharing?.id))
        try Data("Changed after preview".utf8).write(to: URL(fileURLWithPath: file.path))
        await withCheckedContinuation { (continuation: CheckedContinuation<Void, Never>) in
            drag.loadDataRepresentation(forTypeIdentifier: UTType.fileURL.identifier) { data, error in
                XCTAssertNil(data)
                XCTAssertNotNil(error)
                continuation.resume()
            }
        }
        XCTAssertNotNil(home.sharing?.problem)
    }

    @MainActor
    func testTheLastChoiceWinsAndALateAnswerFillsNoOtherSheet() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let home = try await store(in: fixture)
        // Chosen while the first preview is still prepared.
        home.chooseShare { $0.way = .pack }
        home.chooseShare { $0.way = .links }
        home.chooseShare { $0.way = .pack }
        try await eventually { !home.busy }
        XCTAssertEqual(home.sharing?.share?.choice.way, .pack, home.sharing?.problem ?? "")
        let staged = try XCTUnwrap(home.sharing?.ready?.files.first)
        XCTAssertEqual(try Data(contentsOf: URL(fileURLWithPath: staged.path)).prefix(2), Data("PK".utf8))
        home.chooseShare { $0.numbered = true }
        home.sharing = nil
        let items = home.libraryRows.isEmpty ? [ItemRef(key: "none", library: "fixture")] : home.libraryRows.map(\.item)
        home.share(items)
        try await eventually { !home.busy }
        XCTAssertNotEqual(home.sharing?.share?.choice.way, .pack)
        XCTAssertFalse(try XCTUnwrap(home.sharing).numbered)
        XCTAssertTrue(FileManager.default.fileExists(atPath: staged.path))
    }

    @MainActor
    func testWhatIsLeftOutWaitsForAYes() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let home = try await store(in: fixture)
        home.chooseShare { $0.way = .pack; $0.pdfs = true }
        try await eventually { !home.busy }
        let share = try XCTUnwrap(home.sharing?.share, home.sharing?.problem ?? "")
        XCTAssertFalse(share.exclusions.isEmpty)
        XCTAssertNil(home.sharing?.ready)
        home.acknowledgeShare()
        try await eventually { !home.busy }
        XCTAssertNotNil(home.sharing?.ready)
        XCTAssertNil(home.sharing?.share?.acknowledge)
    }

    @MainActor
    func testShareAsLinkWritesUniqueZIPsAndSharesTheSavedFile() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let home = try await store(in: fixture)
        home.chooseShare { $0.way = .pack }
        try await eventually { home.sharing?.ready?.files.first != nil && home.sharing?.share?.choice.way == .pack }
        let staged = try XCTUnwrap(home.sharing?.ready?.files.first)
        let cloud = fixture.root.appendingPathComponent("Invented Cloud", isDirectory: true)
        let folder = HomeCloudFolder(name: "Invented Cloud", path: cloud.path, service: .other)
        var shared: [URL] = []
        await home.shareLink(in: folder) { shared.append($0) }
        XCTAssertNotNil(home.sharing?.problem)
        XCTAssertFalse(FileManager.default.fileExists(atPath: cloud.path))

        let packs = cloud.appendingPathComponent("Ibis Packs", isDirectory: true)
        try FileManager.default.createDirectory(at: packs, withIntermediateDirectories: true)
        let original = packs.appendingPathComponent(staged.filename)
        let originalContents = Data("An earlier invented pack".utf8)
        try originalContents.write(to: original)
        let name = (staged.filename as NSString).deletingPathExtension
        for suffix in [2, 3] {
            await home.shareLink(in: folder) { shared.append($0) }
            let file = try XCTUnwrap(shared.last)
            XCTAssertEqual(file.lastPathComponent, "\(name) \(suffix).zip")
            XCTAssertEqual(try Data(contentsOf: file), try Data(contentsOf: URL(fileURLWithPath: staged.path)))
        }
        XCTAssertEqual(try Data(contentsOf: original), originalContents)
    }

    @MainActor
    func testChangedDocumentStopsSharingCloudCopyAndAnAlreadyStartedDrag() async throws {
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
        home.chooseShare { $0.way = .pack }
        try await eventually { !home.busy }
        let sheet = try XCTUnwrap(home.sharing)
        let file = try XCTUnwrap(sheet.ready?.files.first, sheet.problem ?? "")
        let before = await home.shareItems(sheet: sheet.id)
        XCTAssertEqual(before as? [URL], [URL(fileURLWithPath: file.path)])
        let drag = home.shareFileDrag(file, sheet: sheet.id)
        XCTAssertTrue(drag.hasItemConformingToTypeIdentifier(UTType.zip.identifier))
        XCTAssertTrue(drag.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier))
        try Data("Edited [@fen2023bridges].".utf8).write(to: paper)

        await withCheckedContinuation { (continuation: CheckedContinuation<Void, Never>) in
            drag.loadFileRepresentation(forTypeIdentifier: UTType.zip.identifier) { url, error in
                XCTAssertNil(url)
                XCTAssertNotNil(error)
                continuation.resume()
            }
        }
        XCTAssertNotNil(home.sharing?.problem)
        await withCheckedContinuation { (continuation: CheckedContinuation<Void, Never>) in
            drag.loadDataRepresentation(forTypeIdentifier: UTType.fileURL.identifier) { data, error in
                XCTAssertNil(data)
                XCTAssertNotNil(error)
                continuation.resume()
            }
        }
        let after = await home.shareItems(sheet: sheet.id)
        XCTAssertTrue(after.isEmpty)
        let cloud = HomeCloudFolder(name: "Invented Cloud", path: fixture.root.path, service: .other)
        await home.shareLink(in: cloud) { _ in XCTFail("Shared a stale pack") }
        XCTAssertFalse(FileManager.default.fileExists(atPath: fixture.root.appendingPathComponent("Ibis Packs").path))
        // The window reads the saved document again by itself, so the words for a changed document can change.
        XCTAssertNotNil(home.sharing?.problem)
    }

    @MainActor
    func testSendingRequiresTheReviewedOfferAndSendsOnlyItsConfirmation() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let home = try await store(in: fixture)
        try await eventually { !home.busy }
        let ready = try XCTUnwrap(home.sharing?.ready)
        let offer = HomeSendOffer(confirmation: "invented-confirmation", destination: "Invented service",
                                  label: "Send", review: "Invented draft", unknown: "No answer")
        XCTAssertFalse(ready.sends.contains(offer))
        home.send(offer)
        XCTAssertFalse(home.busy)
        // Nothing but its own end frees the sheet from sending.
        home.sharing?.sending = true
        home.shareFailed(home.sharing?.id)
        home.chooseShare { $0.way = .links }
        home.copyShare()
        XCTAssertEqual(home.sharing?.sending, true)
        XCTAssertNotEqual(home.sharing?.way, .links)
        home.sendEnded(nil, problem: "Invented")
        XCTAssertEqual(home.sharing?.sending, false)
        let data = try JSONEncoder().encode(HomeWork.send(confirmation: "invented-confirmation"))
        let request = try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [String: String])
        XCTAssertEqual(request, ["action": "send", "confirmation": "invented-confirmation"])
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
