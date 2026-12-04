import AppKit
import XCTest
@testable import IbisNative

final class PickerPreviewTests: XCTestCase {
    @MainActor
    func testRapidRowEyesOpenThePreviewAtTheSecondRow() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let store = PickerStore(engine: engine, file: fixture.library)
        defer { store.dismiss() }
        var saved: SettingsResult?
        store.didSaveSettings = { saved = $0 }

        store.present(app: "com.example.invented-writer")
        try await eventually { store.settled && store.libraryReady }
        store.type("invented")
        try await eventually { store.settled && store.rows.count == 2 }
        XCTAssertNil(store.state?.peek)
        let selected = try XCTUnwrap(store.highlight)
        let other = try XCTUnwrap(store.rows.first { $0.id != selected }?.id)

        store.togglePeek(other)
        store.togglePeek(selected)

        try await eventually { saved != nil && store.settled }
        XCTAssertEqual(saved?.preferences.previewPanel, true)
        XCTAssertEqual(store.highlight, selected)
        XCTAssertEqual(store.state?.peek?.item, selected)
    }

    @MainActor
    func testRapidCommandYPressesKeepTheSavedPreviewChoice() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        _ = try await engine.setPreference(.previewPanel, .boolean(true))
        let store = PickerStore(engine: engine, file: fixture.library)
        defer { store.dismiss() }
        var saved: SettingsResult?
        store.didSaveSettings = { saved = $0 }

        store.present(app: "com.example.invented-writer")
        try await eventually { store.settled && store.libraryReady }
        store.type("lantern")
        try await eventually { store.settled && store.state?.peek != nil }
        let selected = try XCTUnwrap(store.highlight)
        let command = try XCTUnwrap(store.matchingAction("y", modifiers: .command))
        XCTAssertEqual(command, .peek)

        XCTAssertTrue(store.run(command))
        XCTAssertTrue(store.run(command))

        try await eventually { saved != nil && store.settled }
        XCTAssertEqual(saved?.preferences.previewPanel, true)
        XCTAssertEqual(store.state?.peek?.item, selected)
    }

    @MainActor
    func testSettingsWindowRefreshesTheIdlePickerPreview() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let store = PickerStore(engine: engine, file: fixture.library)
        let settings = SettingsModel(engine: engine, pasteAccess: { false }, defaults: TestDefaults(),
                                     applied: store.applySettings)
        defer { store.dismiss() }

        store.present(app: "com.example.invented-writer")
        try await eventually { store.settled && store.libraryReady }
        store.type("lantern")
        try await eventually { store.settled && store.highlight != nil }
        XCTAssertNil(store.state?.peek)
        let selected = try XCTUnwrap(store.highlight)
        settings.read()
        try await eventually { !settings.busy && settings.saved != nil && store.settled }

        settings.change(.previewPanel, .boolean(true))
        try await eventually { !settings.busy && store.settled }
        XCTAssertEqual(settings.saved?.preferences.previewPanel, true)
        XCTAssertEqual(store.state?.peek?.item, selected)

        settings.change(.previewPanel, .boolean(false))
        try await eventually { !settings.busy && store.settled }
        XCTAssertEqual(settings.saved?.preferences.previewPanel, false)
        XCTAssertNil(store.state?.peek)
    }
}
