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

        let request = PickerOpenRequest(app: nil, appRun: nil, editor: nil, file: nil, historyDocument: nil, identity: nil, language: .enUS,
                                        presentation: nil, reload: true, resume: nil, rowsFirst: nil, site: nil, summoned: false)
        state.opened(try await engine.openWhenRead(request))
        XCTAssertEqual(libraries.savedCondition, .ready)

        try Data("{".utf8).write(to: fixture.library, options: .atomic)
        let readback = try await engine.readSettings()
        XCTAssertEqual(readback.libraries.first?.missing, false)
        libraries.read(readback.libraries.first)

        let reloaded = try await engine.openWhenRead(request)
        state.opened(reloaded)
        XCTAssertEqual(libraries.savedCondition, .ready, "A warm picker can keep using its last good library.")
        let refreshNotice = try XCTUnwrap(reloaded.state.screen.notice)
        XCTAssertEqual(refreshNotice.placement, .banner)
        XCTAssertEqual(refreshNotice.status?.cause, .libraryRefreshFailed)
        XCTAssertEqual(refreshNotice.status?.fix, .reloadLibrary)
        guard case let .source(name, _) = state.library(selection: nil) else {
            return XCTFail("The source should stay available while the last good copy is usable.")
        }
        XCTAssertEqual(name, fixture.library.lastPathComponent)

        // A fresh picker has no last good copy to fall back to.
        let cold = try await fixture.client().openWhenRead(request)
        state.opened(cold)
        XCTAssertEqual(libraries.savedCondition, .unreadable)
        XCTAssertNil(libraries.missingFile)
        guard case let .unavailable(problem, .choose) = state.library(selection: nil) else {
            return XCTFail("The menu and Settings should show that the saved file cannot be opened.")
        }
        XCTAssertEqual(problem, try XCTUnwrap(cold.status.first { $0.kind == .library }).text)
    }

    @MainActor
    func testSettingsReadSupersedesAnOlderPickerObservationWhenTheFileMovesOrReturns() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let libraries = LibrarySources()
        var state = StatusItemMenu.State(libraries: libraries)
        _ = try await libraries.replace(with: .file(fixture.library), using: engine)

        let request = PickerOpenRequest(app: nil, appRun: nil, editor: nil, file: nil, historyDocument: nil, identity: nil, language: .enUS,
                                        presentation: nil, reload: true, resume: nil, rowsFirst: nil, site: nil, summoned: false)
        state.opened(try await engine.openWhenRead(request))
        XCTAssertEqual(libraries.savedCondition, .ready)

        let moved = fixture.root.appendingPathComponent("Moved.csljson")
        try FileManager.default.moveItem(at: fixture.library, to: moved)
        libraries.read(try await engine.readSettings().libraries.first)
        XCTAssertEqual(libraries.savedCondition, .missing)
        XCTAssertEqual(libraries.missingFile, fixture.library)
        guard case .unavailable(_, .locate(_, let file)) = state.library(selection: nil) else {
            return XCTFail("The Library pane and status menu should offer to find the moved file.")
        }
        XCTAssertEqual(file, fixture.library)

        state.opened(try await engine.openWhenRead(request))
        try FileManager.default.moveItem(at: moved, to: fixture.library)
        libraries.read(try await engine.readSettings().libraries.first)
        XCTAssertNil(libraries.savedCondition)
        XCTAssertNil(libraries.missingFile)
        state.opened(try await engine.openWhenRead(request))
        XCTAssertEqual(libraries.savedCondition, .ready)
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
        libraries.read(try await engine.readSettings().libraries.first)
        XCTAssertEqual(libraries.saved?.missing, true)
        XCTAssertEqual(libraries.replacementMessage, message)
        XCTAssertNotNil(libraries.replacementProblem)
        XCTAssertEqual(libraries.saved?.file, fixture.library.path)

        libraries.read(try await fixture.client().chooseLibrary(replacement).libraries.first)
        XCTAssertEqual(libraries.saved?.file, replacement.path)
        XCTAssertNil(libraries.replacementMessage)
    }
}
