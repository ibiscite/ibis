import AppKit
import CIbisNative
import Foundation
import XCTest
@testable import IbisNative
#if canImport(Sparkle)
import Sparkle
#endif

final class UpdateRestartTests: XCTestCase {
    @MainActor
    func testStagedUpdateInstallsOnlyWhenIbisIsIdle() {
        var citing = true, idle = false, installs = 0
        let staged = StagedUpdate(canRestart: { !citing }, isIdle: { idle }, defaults: TestDefaults(), interval: 3600)
        XCTAssertFalse(staged.installIfIdle())
        staged.stage { installs += 1 }
        XCTAssertTrue(staged.isStaged)

        XCTAssertFalse(staged.installIfIdle(), "a citation in progress holds the update")
        citing = false
        XCTAssertFalse(staged.installIfIdle(), "an open Settings window holds the update")
        idle = true
        citing = true
        XCTAssertFalse(staged.installIfIdle())
        citing = false
        XCTAssertTrue(staged.installIfIdle())
        XCTAssertEqual(installs, 1)
        XCTAssertTrue(staged.restarting)
        XCTAssertFalse(staged.installIfIdle())
        XCTAssertFalse(staged.restartNow())
        XCTAssertEqual(installs, 1)

        staged.finished(error: nil)
        XCTAssertFalse(staged.isStaged)
        XCTAssertFalse(staged.restarting)
        XCTAssertFalse(staged.installIfIdle())
        XCTAssertEqual(installs, 1)
    }

    @MainActor
    func testUpdaterKeepsItsLastFailureWithoutTheMessage() throws {
        let defaults = TestDefaults()
        let staged = StagedUpdate(canRestart: { true }, isIdle: { false }, defaults: defaults, interval: 3600)
        let then = Date(timeIntervalSince1970: 1_000), later = Date(timeIntervalSince1970: 2_000)
        staged.failed(nil, now: then)
        staged.failed(CocoaError(.userCancelled), now: then)
        staged.failed(NSError(domain: "SUSparkleErrorDomain", code: 1001), now: then)
        staged.finished(error: NSError(domain: "SUSparkleErrorDomain", code: 4007), now: then)
        XCTAssertNil(StagedUpdate.lastFailure(defaults: defaults))

        staged.failed(NSError(domain: "SUSparkleErrorDomain", code: 2001,
                              userInfo: [NSLocalizedDescriptionKey: "Could not write /Users/invented/file"]), now: then)
        XCTAssertEqual(StagedUpdate.lastFailure(defaults: defaults),
                       .init(domain: "SUSparkleErrorDomain", code: 2001, date: then))
        staged.finished(error: NSError(domain: "SUSparkleErrorDomain", code: 3001), now: later)
        staged.finished(error: nil, now: later)
        XCTAssertEqual(StagedUpdate.lastFailure(defaults: defaults),
                       .init(domain: "SUSparkleErrorDomain", code: 3001, date: later))
        let stored = try XCTUnwrap(defaults.dictionary(forKey: "lastUpdateFailure"))
        XCTAssertEqual(Set(stored.keys), ["domain", "code", "date"])
    }

    #if canImport(Sparkle)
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
        try await store.waitForDismissal()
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
        var clock = Date(timeIntervalSinceReferenceDate: 0)
        let store = PickerStore(engine: fixture.client(), file: fixture.library, now: { clock },
                                nativePasteDecision: { _, _, _ in IbisCopied })

        store.present(app: nil)
        try await eventually { store.settled && store.libraryReady }
        store.type("north")
        store.dismiss()
        try await store.waitForDismissal()
        XCTAssertFalse(store.canRestartForUpdate)
        let retention = TimeInterval(ibis_native_picker_draft_retention_seconds())
        clock += retention - 1
        XCTAssertFalse(store.canRestartForUpdate)
        clock += 1
        XCTAssertTrue(store.canRestartForUpdate)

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
        try await store.waitForDismissal()
        XCTAssertFalse(store.canRestartForUpdate)

        store.present(app: fixture.opening.app)
        try await eventually { store.settled && store.resumed != nil && store.highlight == selected }
        store.startOver()
        try await eventually { store.settled && store.resumed == nil }
        store.dismiss()
        try await store.waitForDismissal()
        XCTAssertTrue(store.canRestartForUpdate)
    }

}
