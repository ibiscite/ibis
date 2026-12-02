import AppKit
import CIbisNative
import Foundation
import XCTest
@testable import IbisNative
#if canImport(Sparkle)
import Sparkle
#endif

final class UpdateRestartTests: XCTestCase {
    private let suite = "IbisUpdateRestartTests.\(UUID().uuidString)"

    override func tearDown() {
        UserDefaults(suiteName: suite)?.removePersistentDomain(forName: suite)
        super.tearDown()
    }

    @MainActor
    func testStagedUpdateInstallsOnlyWhenIbisIsIdle() {
        var citing = true, idle = false, installs = 0
        let staged = StagedUpdate(canRestart: { !citing }, isIdle: { idle }, interval: 3600)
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
    func testRestartToUpdateNeedsOnlyNoCitationInProgress() {
        var citing = true, installs = 0
        let staged = StagedUpdate(canRestart: { !citing }, isIdle: { false }, interval: 3600)
        staged.stage { installs += 1 }
        XCTAssertFalse(staged.restartNow())
        citing = false
        XCTAssertTrue(staged.restartNow())
        XCTAssertEqual(installs, 1)
    }

    @MainActor
    func testStagingLooksForIdleAfterSparkleReturnsAndNotUnderAMenu() {
        var installs = 0
        let staged = StagedUpdate(canRestart: { true }, isIdle: { true }, interval: 3600)
        staged.stage { installs += 1 }
        XCTAssertEqual(installs, 0, "Sparkle's callback returns before the update installs")
        // An open menu runs the event-tracking mode.
        RunLoop.main.run(mode: .eventTracking, before: Date(timeIntervalSinceNow: 0.1))
        XCTAssertEqual(installs, 0, "an open menu holds the update")
        RunLoop.main.run(mode: .default, before: Date(timeIntervalSinceNow: 0.1))
        XCTAssertEqual(installs, 1)
    }

    @MainActor
    func testUpdaterKeepsItsLastFailureWithoutTheMessage() throws {
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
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
    @MainActor
    func testStagedRestartRechecksTheDraftAndHasNoKeyEquivalent() async throws {
        _ = NSApplication.shared
        let fixture = try Fixture()
        try FileManager.default.createDirectory(at: fixture.settings.deletingLastPathComponent(),
                                                withIntermediateDirectories: true)
        try Data(#"{"schema_version":2,"recent_citations":false}"#.utf8).write(to: fixture.settings)
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library, nativePasteDecision: { _, _, _ in IbisCopied })
        let directory = fixture.root.appendingPathComponent("UpdateFixture.app")
        let contents = directory.appendingPathComponent("Contents")
        try FileManager.default.createDirectory(at: contents, withIntermediateDirectories: true)
        let info: [String: Any] = [
            "CFBundleIdentifier": "com.ibiscite.ibis.native",
            "CFBundlePackageType": "APPL",
            "SUFeedURL": "https://example.invalid/appcast.xml",
            "SUPublicEDKey": Data(repeating: 0, count: 32).base64EncodedString(),
            "SURequireSignedFeed": true,
            "SUVerifyUpdateBeforeExtraction": true,
            "SUSignedFeedFailureExpirationInterval": 0,
            "SUEnableAutomaticChecks": true,
            "SUAllowsAutomaticUpdates": true,
            "SUAutomaticallyUpdate": true,
            "SUShowReleaseNotes": false,
            "IbisReleaseNotes": ["Library access is easier to find.", "The picker restores a saved shortcut."],
        ]
        let plist = try PropertyListSerialization.data(fromPropertyList: info, format: .binary, options: 0)
        try plist.write(to: contents.appendingPathComponent("Info.plist"))
        let bundle = try XCTUnwrap(Bundle(url: directory))
        let subject = try XCTUnwrap(NightlyUpdater.make(
            bundle: bundle, staged: StagedUpdate(canRestart: { store.canRestartForUpdate }, isIdle: { false })))
        let sparkle = SPUUpdater(hostBundle: bundle, applicationBundle: bundle, userDriver: subject, delegate: subject)
        XCTAssertNil(subject.restartItem)
        XCTAssertEqual(subject.releaseNotes?.string, "Library access is easier to find.\nThe picker restores a saved shortcut.")

        var installs = 0
        XCTAssertTrue(subject.updater(sparkle, willInstallUpdateOnQuit: SUAppcastItem.empty()) {
            XCTAssertTrue(subject.restarting)
            installs += 1
        })
        let item = try XCTUnwrap(subject.restartItem)
        let action = try XCTUnwrap(item.action)
        XCTAssertEqual(item.title, "Restart to Update")
        XCTAssertTrue(item.keyEquivalent.isEmpty)
        XCTAssertTrue(item.isEnabled)

        store.present(app: nil)
        try await eventually { store.settled && store.libraryReady }
        store.type("north")
        try await eventually { store.settled && store.highlight != nil }
        store.add()
        store.dismiss()
        try await store.waitForDismissal()
        XCTAssertFalse(subject.canTerminate)
        XCTAssertTrue(NSApp.sendAction(action, to: item.target, from: item))
        XCTAssertEqual(installs, 0)
        XCTAssertFalse(try XCTUnwrap(subject.restartItem).isEnabled)

        store.present(app: nil)
        try await eventually { store.settled && store.resumed != nil && store.added.count == 1 }
        store.startOver()
        try await eventually { store.settled && store.query.isEmpty && store.added.isEmpty }
        store.dismiss()
        try await store.waitForDismissal()
        XCTAssertTrue(subject.canTerminate)
        XCTAssertTrue(NSApp.sendAction(action, to: item.target, from: item))
        XCTAssertTrue(subject.restarting)
        XCTAssertNil(subject.restartItem)
        XCTAssertTrue(NSApp.sendAction(action, to: item.target, from: item))
        XCTAssertEqual(installs, 1)
        subject.updater(sparkle, didFinishUpdateCycleFor: .updatesInBackground, error: CocoaError(.userCancelled))
        XCTAssertFalse(subject.restarting)
        XCTAssertNil(subject.restartItem)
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
