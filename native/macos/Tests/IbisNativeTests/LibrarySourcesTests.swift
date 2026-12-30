import Combine
import Foundation
import XCTest
@testable import IbisNative

final class LibrarySourcesTests: XCTestCase {
    @MainActor
    func testCorruptSavedFileUsesTheEngineOpeningStatus() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let libraries = LibrarySources()
        var state = StatusItemMenu.State(libraries: libraries)
        _ = try await libraries.replace(with: .file(fixture.library), using: engine)

        let request = PickerOpenRequest(app: nil, appRun: nil, choose: nil, editor: nil, file: nil, historyDocument: nil, identity: nil, language: .enUS,
                                        practice: nil, presentation: nil, reload: true, resume: nil, site: nil, summoned: false, vault: nil, writerToken: nil)
        state.opened(try await engine.openWhenRead(request))
        XCTAssertEqual(libraries.opened?.libraries.first?.condition, .ready)

        try Data("{".utf8).write(to: fixture.library, options: .atomic)
        let readback = try await engine.readSettings()
        XCTAssertEqual(readback.libraries.first?.missing, false)
        libraries.read(readback)

        let reloaded = try await engine.openWhenRead(request)
        state.opened(reloaded)
        XCTAssertEqual(libraries.opened?.libraries.first?.condition, .ready, "A warm picker can keep using its last good library.")
        let refreshNotice = try XCTUnwrap(reloaded.status.first { $0.cause == .libraryRefreshFailed })
        let scene = try await engine.draw(in: reloaded.revision) { $0.says.contains { $0.text == refreshNotice.text } }
        XCTAssertEqual(scene.says.first?.kind, .problem)
        XCTAssertEqual(refreshNotice.cause, .libraryRefreshFailed)
        XCTAssertEqual(refreshNotice.fix, .reloadLibrary)
        XCTAssertEqual(state.library?.summary, fixture.library.lastPathComponent)
        XCTAssertEqual(state.library?.actions.first?.command, .open)

        // A fresh picker has nothing to fall back on, and says that the file cannot be read.
        let cold = try await fixture.client().openWhenRead(request)
        state.opened(cold)
        XCTAssertEqual(libraries.opened?.libraries.first?.condition, .unreadable)
        XCTAssertEqual(cold.status.first?.cause, .libraryUnreadable)
        XCTAssertEqual(cold.status.first?.fix, .chooseLibrary)
    }

    @MainActor
    func testSettingsReadSupersedesAnOlderPickerObservationWhenTheFileMovesOrReturns() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let libraries = LibrarySources()
        var state = StatusItemMenu.State(libraries: libraries)
        _ = try await libraries.replace(with: .file(fixture.library), using: engine)

        let request = PickerOpenRequest(app: nil, appRun: nil, choose: nil, editor: nil, file: nil, historyDocument: nil, identity: nil, language: .enUS,
                                        practice: nil, presentation: nil, reload: true, resume: nil, site: nil, summoned: false, vault: nil, writerToken: nil)
        state.opened(try await engine.openWhenRead(request))
        XCTAssertEqual(libraries.opened?.libraries.first?.condition, .ready)

        let moved = fixture.root.appendingPathComponent("Moved.csljson")
        try FileManager.default.moveItem(at: fixture.library, to: moved)
        libraries.read(try await engine.readSettings())
        XCTAssertEqual(libraries.saved?.missing, true)
        XCTAssertEqual(state.library?.actions.map(\.command), [.locate])
        XCTAssertEqual(state.library?.file, fixture.library.path)

        state.opened(try await engine.openWhenRead(request))
        try FileManager.default.moveItem(at: moved, to: fixture.library)
        libraries.read(try await engine.readSettings())
        XCTAssertNil(libraries.opened, "The file is back, and nothing has read it yet.")
        state.opened(try await engine.openWhenRead(request))
        XCTAssertEqual(libraries.opened?.libraries.first?.condition, .ready)
    }

    @MainActor
    func testRefusedSettingsLibraryChoiceShowsEngineMessageUntilSuccess() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let libraries = LibrarySources()
        _ = try await libraries.replace(with: .file(fixture.library), using: engine)
        let note = fixture.root.appendingPathComponent("Invented notes.txt")
        try Data("Lanterns at North Quay".utf8).write(to: note)

        do {
            _ = try await libraries.replace(with: .file(note), using: engine)
            return XCTFail("The engine accepted a non-library file.")
        } catch let error as EngineClient.Rejected {
            XCTAssertEqual(error.data.reason, .unknownFormat)
            let message = try XCTUnwrap(libraries.replacementMessage)
            XCTAssertFalse(message.isEmpty)
            XCTAssertEqual(message, error.data.text)
        }

        // A refused retry may change the message, but it never removes it.
        var retryMessages: [String?] = []
        let observation = libraries.$replacementMessage.dropFirst().sink { retryMessages.append($0) }
        do {
            _ = try await libraries.replace(with: .file(note), using: engine)
            return XCTFail("The engine accepted the same non-library file on retry.")
        } catch let error as EngineClient.Rejected {
            XCTAssertEqual(retryMessages, [error.data.text])
        }
        observation.cancel()

        _ = try await libraries.replace(with: .file(fixture.library), using: engine)
        XCTAssertEqual(libraries.saved?.file, fixture.library.path)
        XCTAssertNil(libraries.replacementMessage)
        XCTAssertNil(libraries.replacementProblem)
    }

    @MainActor
    func testRefusedReplacementMessageStaysWithTheSavedLibrary() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let libraries = LibrarySources()
        _ = try await libraries.replace(with: .file(fixture.library), using: engine)
        let damaged = fixture.root.appendingPathComponent("Damaged.csljson")
        try Data("{".utf8).write(to: damaged)

        do {
            _ = try await libraries.replace(with: .file(damaged), using: engine)
            return XCTFail("The engine accepted a damaged replacement.")
        } catch let error as EngineClient.Rejected {
            XCTAssertEqual(libraries.replacementMessage, error.data.text)
        }
        let message = try XCTUnwrap(libraries.replacementMessage)
        let replacement = fixture.root.appendingPathComponent("New collection.csljson")
        try FileManager.default.moveItem(at: fixture.library, to: replacement)
        libraries.read(try await engine.readSettings())
        XCTAssertEqual(libraries.saved?.missing, true)
        XCTAssertEqual(libraries.replacementMessage, message)
        XCTAssertNotNil(libraries.replacementProblem)
        XCTAssertEqual(libraries.saved?.file, fixture.library.path)

        libraries.read(try await fixture.client().chooseLibrary(replacement))
        XCTAssertEqual(libraries.saved?.file, replacement.path)
        XCTAssertNil(libraries.replacementMessage)
    }

    @MainActor
    func testAnotherLibraryIsAChangeAndTheFirstReadingIsNot() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let libraries = LibrarySources()
        var changes = 0
        let watch = libraries.changes.sink { changes += 1 }
        defer { watch.cancel() }
        // For a reading that should emit nothing, wait for the same run loop to deliver
        // a marker scheduled after the library's zero-delay debounce.
        func settle() async throws {
            var delivered = false
            let marker = Just(()).delay(for: .zero, scheduler: RunLoop.main).sink { delivered = true }
            defer { marker.cancel() }
            try await eventually { delivered }
        }

        // Nothing is chosen yet.
        libraries.read(try await engine.readSettings())
        try await settle()
        XCTAssertEqual(changes, 0)
        _ = try await libraries.replace(with: .file(fixture.library), using: engine)
        try await eventually { changes > 0 }
        XCTAssertEqual(changes, 1, "The first file chosen is another library too.")
        _ = try await libraries.replace(with: .file(fixture.library), using: engine)
        try await settle()
        XCTAssertEqual(changes, 1, "The same file again changes nothing.")
    }
}
