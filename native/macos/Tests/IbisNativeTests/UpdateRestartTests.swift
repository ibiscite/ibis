import AppKit
import CIbisNative
import Foundation
import XCTest
@testable import IbisNative

final class UpdateRestartTests: XCTestCase {
    #if canImport(Sparkle)
    @MainActor
    func testUpdateConfirmationGivesReturnToLater() throws {
        _ = NSApplication.shared
        let alert = NightlyUpdater.confirmation(version: "2")
        let later = try XCTUnwrap(alert.buttons.first)
        let install = try XCTUnwrap(alert.buttons.last)

        XCTAssertEqual(later.title, "Later")
        XCTAssertEqual(later.keyEquivalent, "\r")
        XCTAssertEqual(install.title, "Install")
        XCTAssertTrue(install.keyEquivalent.isEmpty)
        XCTAssertTrue(alert.window.defaultButtonCell === later.cell)
    }
    #endif

    @MainActor
    func testDismissedCitationWithRecentCitationsOffBlocksUpdateUntilCleared() async throws {
        let fixture = try Fixture()
        try FileManager.default.createDirectory(at: fixture.settings.deletingLastPathComponent(),
                                                withIntermediateDirectories: true)
        try Data(#"{"schema_version":2,"recent_citations":false}"#.utf8).write(to: fixture.settings)
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library, nativePasteDecision: { _, _, _ in IbisCopied })

        XCTAssertTrue(store.canRestartForUpdate)
        store.present(app: nil)
        XCTAssertFalse(store.canRestartForUpdate)
        try await eventually { store.settled && store.libraryReady }
        store.type("north")
        try await eventually { store.settled && store.highlight != nil }
        store.add()
        store.dismiss()
        await store.dismissal?.value
        XCTAssertFalse(store.canRestartForUpdate)

        store.present(app: nil)
        try await eventually { store.settled && store.resumed != nil && store.added.count == 1 }
        let persisted = fixture.settings.deletingLastPathComponent().appendingPathComponent("picker-draft.json")
        XCTAssertFalse(FileManager.default.fileExists(atPath: persisted.path))
        store.startOver()
        try await eventually { store.settled && store.added.isEmpty && store.query.isEmpty }
        store.dismiss()
        try await eventually { store.canRestartForUpdate }
    }

    @MainActor
    func testDismissedSearchAloneBlocksUpdateUntilCleared() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library, nativePasteDecision: { _, _, _ in IbisCopied })

        store.present(app: nil)
        try await eventually { store.settled && store.libraryReady }
        store.type("north")
        store.dismiss()
        await store.dismissal?.value
        XCTAssertFalse(store.canRestartForUpdate)

        store.present(app: nil)
        try await eventually { store.settled && store.resumed != nil && store.query == "north" }
        store.startOver()
        try await eventually { store.settled && store.query.isEmpty }
        store.dismiss()
        try await eventually { store.canRestartForUpdate }
    }

    @MainActor
    func testDismissedRecentSelectionBlocksUpdateUntilCleared() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        for query in ["north", "bridges"] {
            _ = try await engine.open(fixture.opening)
            let typed = try await engine.typed(query)
            let preview = try XCTUnwrap(typed.preview)
            let delivery = UUID().uuidString.replacingOccurrences(of: "-", with: "").lowercased()
            let request = PickerDeliverRequest(contentHash: preview.contentHash, delivery: delivery,
                                               paste: false, ticket: preview.ticket)
            let result = try await engine.deliver(request) { _ in 1 }
            XCTAssertEqual(result, IbisCopied)
        }
        let store = PickerStore(engine: engine, file: fixture.library, nativePasteDecision: { _, _, _ in IbisCopied })
        store.present(app: fixture.opening.app)
        try await eventually { store.settled && store.rows.count == 2 }
        let selected = try XCTUnwrap(store.rows.last?.id)
        store.move(1)
        try await eventually { store.settled && store.highlight == selected }
        XCTAssertTrue(store.query.isEmpty && store.added.isEmpty)
        store.dismiss()
        await store.dismissal?.value
        XCTAssertFalse(store.canRestartForUpdate)

        store.present(app: fixture.opening.app)
        try await eventually { store.settled && store.resumed != nil && store.highlight == selected }
        store.startOver()
        try await eventually { store.settled && store.resumed == nil }
        store.dismiss()
        await store.dismissal?.value
        XCTAssertTrue(store.canRestartForUpdate)
    }

}
