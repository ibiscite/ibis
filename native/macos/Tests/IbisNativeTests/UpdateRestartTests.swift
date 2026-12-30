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
        let staged = StagedUpdate(canRestart: { !citing }, isIdle: { idle }, defaults: MemoryPreferences(), interval: 3600)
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
        let staged = StagedUpdate(canRestart: { !citing }, isIdle: { false }, defaults: MemoryPreferences(), interval: 3600)
        staged.stage { installs += 1 }
        XCTAssertFalse(staged.restartNow())
        citing = false
        XCTAssertTrue(staged.restartNow())
        XCTAssertEqual(installs, 1)
    }

    @MainActor
    func testAnOpenFormHoldsTheUpdateUntilItIsAskedForAgain() {
        var form = true, installs = 0
        let staged = StagedUpdate(canRestart: { true }, isIdle: { false }, showForm: { form },
                                  defaults: MemoryPreferences(), interval: 3600)
        // Asked for before the download ended.
        staged.stage({ installs += 1 }, requested: true)
        XCTAssertFalse(staged.installIfIdle())
        XCTAssertFalse(staged.request())
        form = false
        XCTAssertFalse(staged.installIfIdle(), "the press before the form does not count any more")
        XCTAssertEqual(installs, 0)
        XCTAssertTrue(staged.request())
        XCTAssertEqual(installs, 1)
    }

    @MainActor
    func testStagingLooksForIdleAfterSparkleReturnsAndNotUnderAMenu() {
        var installs = 0
        let staged = StagedUpdate(canRestart: { true }, isIdle: { true }, defaults: MemoryPreferences(), interval: 3600)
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
        let defaults = MemoryPreferences()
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
    func testStagedRestartRechecksTheDraft() async throws {
        _ = NSApplication.shared
        let fixture = try Fixture()
        try FileManager.default.createDirectory(at: fixture.settings.deletingLastPathComponent(),
                                                withIntermediateDirectories: true)
        try Data(#"{"schema_version":2,"recent_citations":false}"#.utf8).write(to: fixture.settings)
        try fixture.identifyDaemon()
        let store = SceneDriver(engine: fixture.client(), file: fixture.library)
        let panel = CitationWindow(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences())
        panel.pinned = ("com.example.invented", "Invented", NSScreen.main)
        defer { panel.dismiss() }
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
            bundle: bundle, staged: StagedUpdate(canRestart: { store.canRestartForUpdate },
                                                 isIdle: { false }, defaults: MemoryPreferences())))
        let sparkle = SPUUpdater(hostBundle: bundle, applicationBundle: bundle, userDriver: subject, delegate: subject)
        XCTAssertFalse(subject.status.isReady)
        XCTAssertEqual(subject.releaseNotes?.string, "Library access is easier to find.\nThe picker restores a saved shortcut.")

        var installs = 0
        XCTAssertTrue(subject.updater(sparkle, willInstallUpdateOnQuit: SUAppcastItem.empty()) {
            XCTAssertTrue(subject.restarting)
            installs += 1
        })
        XCTAssertEqual(subject.status.menuEntry, .init(title: "Restart to Update", isEnabled: true, action: .restartToUpdate))

        panel.summon()
        try await eventually { store.settled && store.catalog != nil }
        store.type("north")
        try await eventually { store.settled && store.scene?.marked != nil }
        store.pressButton("add")
        panel.dismiss()
        try await store.waitForDismissal()
        XCTAssertFalse(subject.canTerminate)
        subject.status.performMenuEntry()
        XCTAssertEqual(installs, 0)
        XCTAssertFalse(subject.status.menuEntry.isEnabled)

        panel.summon()
        try await eventually { store.settled && store.citation.first?.added == true }
        store.pressButton("cmd-StartOver")
        try await eventually { store.settled && panel.field.stringValue.isEmpty && store.citation.isEmpty }
        panel.dismiss()
        try await store.waitForDismissal()
        XCTAssertTrue(subject.canTerminate)
        subject.status.performMenuEntry()
        XCTAssertTrue(subject.restarting)
        XCTAssertFalse(subject.status.menuEntry.isEnabled)
        subject.status.performMenuEntry()
        XCTAssertEqual(installs, 1)
        subject.updater(sparkle, didFinishUpdateCycleFor: .updatesInBackground, error: CocoaError(.userCancelled))
        XCTAssertFalse(subject.restarting)
        XCTAssertFalse(subject.status.isReady)
    }
    #endif

    @MainActor
    func testDismissedCitationWithRecentCitationsOffBlocksUpdateUntilCleared() async throws {
        let fixture = try Fixture()
        try FileManager.default.createDirectory(at: fixture.settings.deletingLastPathComponent(),
                                                withIntermediateDirectories: true)
        try Data(#"{"schema_version":2,"recent_citations":false}"#.utf8).write(to: fixture.settings)
        try fixture.identifyDaemon()
        let store = SceneDriver(engine: fixture.client(), file: fixture.library)
        let panel = CitationWindow(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences())
        panel.pinned = ("com.example.invented", "Invented", NSScreen.main)
        defer { panel.dismiss() }

        XCTAssertTrue(store.canRestartForUpdate)
        panel.summon()
        XCTAssertFalse(store.canRestartForUpdate)
        try await eventually { store.settled && store.catalog != nil }
        store.type("north")
        try await eventually { store.settled && store.scene?.marked != nil }
        store.pressButton("add")
        panel.dismiss()
        try await store.waitForDismissal()
        XCTAssertFalse(store.canRestartForUpdate)

        panel.summon()
        try await eventually { store.settled && store.citation.first?.added == true }
        let persisted = fixture.settings.deletingLastPathComponent().appendingPathComponent("picker-draft.json")
        XCTAssertFalse(FileManager.default.fileExists(atPath: persisted.path))
        store.pressButton("cmd-StartOver")
        try await eventually { store.settled && store.citation.isEmpty && panel.field.stringValue.isEmpty }
        panel.dismiss()
        try await eventually { store.canRestartForUpdate }
    }

    @MainActor
    func testDismissedSearchAloneBlocksUpdateUntilCleared() async throws {
        let (fixture, panel) = try await pickerWindow()
        defer { panel.dismiss(); withExtendedLifetime(fixture) {} }
        let store = panel.store
        store.type("no matching title")
        try await eventually { store.settled && store.citation.isEmpty }
        panel.dismiss()
        try await store.waitForDismissal()
        XCTAssertFalse(store.canRestartForUpdate)
        panel.summon()
        try await eventually { store.settled && panel.field.stringValue == "no matching title" }
        store.pressButton("cmd-StartOver")
        try await eventually { panel.field.stringValue.isEmpty && store.canRestartForUpdate }
    }

    @MainActor
    func testDismissedSelectionBlocksUpdateUntilCleared() async throws {
        let (fixture, panel) = try await pickerWindow()
        defer { panel.dismiss(); withExtendedLifetime(fixture) {} }
        let store = panel.store
        store.type("invented")
        try await eventually { store.settled && store.references.count == 2 }
        try send("\u{f701}", key: 125, to: panel)
        try await eventually { store.scene?.marked == 1 }
        let selected = store.references[1].id
        panel.dismiss()
        try await store.waitForDismissal()
        XCTAssertFalse(store.canRestartForUpdate)
        panel.summon()
        try await eventually { store.settled && store.citation.first?.item == selected }
        store.pressButton("cmd-StartOver")
        try await eventually { store.canRestartForUpdate }
    }
}
