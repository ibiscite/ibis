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
        let chosen = try await engine.chooseLibrary(fixture.library)
        state.choseLibrary(chosen)

        let request = PickerOpenRequest(app: nil, editor: nil, file: nil, identity: nil, language: .enUS,
                                        reload: true, resume: nil, site: nil, summoned: false)
        state.opened(try await engine.open(request))
        XCTAssertEqual(libraries.savedCondition, .ready)

        try Data("{".utf8).write(to: fixture.library, options: .atomic)
        let readback = try await engine.readSettings()
        XCTAssertEqual(readback.libraries.first?.missing, false)
        libraries.read(readback.libraries.first)
        state.opened(try await engine.open(request))
        XCTAssertEqual(libraries.savedCondition, .unreadable)
        XCTAssertNil(libraries.missingFile)
        guard case .unavailable(_, .choose) = state.library(selection: nil) else {
            return XCTFail("The menu and Settings should show that the saved file cannot be opened.")
        }
    }

    @MainActor
    func testSettingsReadSupersedesAnOlderPickerObservationWhenTheFileMovesOrReturns() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let libraries = LibrarySources()
        var state = StatusItemMenu.State(libraries: libraries)
        state.choseLibrary(try await engine.chooseLibrary(fixture.library))

        let request = PickerOpenRequest(app: nil, editor: nil, file: nil, identity: nil, language: .enUS,
                                        reload: true, resume: nil, site: nil, summoned: false)
        state.opened(try await engine.open(request))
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

        state.opened(try await engine.open(request))
        try FileManager.default.moveItem(at: moved, to: fixture.library)
        libraries.read(try await engine.readSettings().libraries.first)
        XCTAssertNil(libraries.savedCondition)
        XCTAssertNil(libraries.missingFile)
        state.opened(try await engine.open(request))
        XCTAssertEqual(libraries.savedCondition, .ready)
    }

    @MainActor
    func testPickerReplacementClearsSettingsReplacementError() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let libraries = LibrarySources()
        var state = StatusItemMenu.State(libraries: libraries)
        state.choseLibrary(try await engine.chooseLibrary(fixture.library))
        let damaged = fixture.root.appendingPathComponent("Damaged.csljson")
        try Data("{".utf8).write(to: damaged)

        libraries.beginReplacement()
        do {
            _ = try await engine.chooseLibrary(damaged)
            XCTFail("The engine accepted a damaged replacement.")
        } catch {
            libraries.rejectReplacement(error)
        }
        libraries.finishReplacement()
        XCTAssertNotNil(libraries.replacementProblem)
        XCTAssertEqual(libraries.saved?.file, fixture.library.path)

        let replacement = fixture.root.appendingPathComponent("New collection.csljson")
        try FileManager.default.copyItem(at: fixture.library, to: replacement)
        state.choseLibrary(try await engine.chooseLibrary(replacement))
        XCTAssertEqual(libraries.saved?.file, replacement.path)
        XCTAssertNil(libraries.replacementProblem)
    }
}
