import AppKit
import XCTest
@testable import IbisNative

final class UpdateStatusTests: XCTestCase {
    @MainActor
    private final class Driver {
        var checks = 0, installs = 0, restarts = 0
        var canCheck = true, canRestart = true
        var automatic: [Bool] = []

        func status(_ phase: UpdateStatus.Phase = .idle(lastChecked: nil)) -> UpdateStatus {
            UpdateStatus(phase: phase, automatic: true, check: { [unowned self] in
                checks += 1
                return canCheck
            }, install: { [unowned self] in installs += 1 }, restart: { [unowned self] in
                restarts += 1
                return true
            }, canRestart: { [unowned self] in canRestart }, setAutomatic: { [unowned self] in automatic.append($0) })
        }
    }

    @MainActor
    func testEveryPhaseIsADeclaredStateWithItsWords() throws {
        let declared = try XCTUnwrap(SettingsDeclaration.pages.flatMap(\.groups).flatMap(\.rows).first {
            $0.binding == .native(key: .updates)
        })
        guard case let .status(states) = declared.control else { return XCTFail("Updates is a status row") }
        let driver = Driver()
        let today = Date()
        let phases: [UpdateStatus.Phase] = [
            .idle(lastChecked: nil), .idle(lastChecked: today), .checking, .available(version: "0.5"),
            .downloading(version: "0.5", fraction: 0.4), .ready(version: "0.5"), .failed,
        ]
        var words: [String] = []
        for phase in phases {
            let status = driver.status(phase)
            let state = try XCTUnwrap(states.first { $0.id == status.stateID }, status.stateID)
            let text = SettingsDeclaration.text(state.text, status.value)
            XCTAssertFalse(text.contains("{IBIS_VALUE}"), text)
            words.append(text)
            if let action = state.action { XCTAssertTrue(status.canPerform(action.id), "\(phase) offers \(action.id)") }
        }
        XCTAssertEqual(Set(states.map(\.id)), Set(phases.map { driver.status($0).stateID }))
        XCTAssertEqual(words[0], "Not checked yet")
        XCTAssertEqual(words[1], "Last checked " + today.formatted(date: .omitted, time: .shortened))
        XCTAssertEqual(words[3], "Ibis 0.5 is available")
        XCTAssertEqual(words[4], "Downloading Ibis 0.5…")
        XCTAssertEqual(words[5], "Ibis 0.5 is ready")
        XCTAssertEqual(driver.status(.downloading(version: "0.5", fraction: 0.4)).fraction, 0.4)
    }

    @MainActor
    func testAPersonChecksInstallsAndRestartsOnlyWhenEachCanRun() {
        let driver = Driver()
        let status = driver.status()
        var changes = 0
        status.changed = { changes += 1 }

        status.perform(.installUpdate)
        status.perform(.restartToUpdate)
        XCTAssertEqual([driver.installs, driver.restarts], [0, 0], "nothing found, nothing staged")

        driver.canCheck = false
        status.perform(.checkForUpdates)
        XCTAssertEqual(status.phase, .idle(lastChecked: nil), "a session in progress keeps its own state")
        driver.canCheck = true
        status.perform(.checkForUpdates)
        XCTAssertEqual(status.phase, .checking)
        XCTAssertFalse(status.canPerform(.checkForUpdates))
        XCTAssertEqual(status.menuEntry, .init(title: "Checking…", isEnabled: false))

        status.found(version: "0.5", downloading: false)
        XCTAssertEqual(status.menuEntry, .init(title: "Install and Relaunch", isEnabled: true, action: .installUpdate))
        status.performMenuEntry(.checkForUpdates)
        XCTAssertEqual([driver.checks, driver.installs], [2, 0], "a menu shown before the update was found never installs it")
        status.performMenuEntry()
        XCTAssertEqual(driver.installs, 1)
        XCTAssertEqual(status.phase, .downloading(version: "0.5", fraction: nil))
        status.progress(0.25)
        XCTAssertEqual(status.phase, .downloading(version: "0.5", fraction: 0.25))
        XCTAssertEqual(status.menuEntry, .init(title: "Downloading Ibis 0.5…", isEnabled: false))

        status.ready(version: "0.5")
        status.progress(0.9)
        XCTAssertEqual(status.phase, .ready(version: "0.5"), "progress never undoes a staged update")
        XCTAssertTrue(status.isReady)
        driver.canRestart = false
        XCTAssertEqual(status.menuEntry, .init(title: "Restart to Update", isEnabled: false, action: .restartToUpdate))
        status.perform(.restartToUpdate)
        XCTAssertEqual(driver.restarts, 0, "a citation in progress holds the restart")
        driver.canRestart = true
        status.performMenuEntry()
        XCTAssertEqual(driver.restarts, 1)
        XCTAssertEqual(changes, 5)

        status.automatic = false
        status.automatic = false
        XCTAssertEqual(driver.automatic, [false])
    }

    @MainActor
    func testTheCycleEndsInTheRightPhase() {
        let driver = Driver()
        let then = Date(timeIntervalSince1970: 1_000)
        let noUpdate = NSError(domain: "SUSparkleErrorDomain", code: 1001)

        let quiet = driver.status()
        quiet.checking()
        quiet.found(version: "0.5", downloading: true)
        XCTAssertEqual(quiet.phase, .downloading(version: "0.5", fraction: nil), "automatic updates fetch by themselves")
        quiet.ready(version: "0.5")
        quiet.cycleEnded(lastChecked: then, error: nil, staged: true)
        XCTAssertEqual(quiet.phase, .ready(version: "0.5"))
        quiet.found(version: "0.6", downloading: true)
        XCTAssertEqual(quiet.phase, .ready(version: "0.5"))
        quiet.cycleEnded(lastChecked: then, error: CocoaError(.userCancelled), staged: false)
        XCTAssertEqual(quiet.phase, .idle(lastChecked: then), "Sparkle dropped the staged update")

        let none = driver.status()
        none.checking()
        none.cycleEnded(lastChecked: then, error: noUpdate, staged: false)
        XCTAssertEqual(none.phase, .idle(lastChecked: then), "no update is not a failure")
        none.failed(noUpdate)
        none.failed(nil)
        XCTAssertEqual(none.phase, .idle(lastChecked: then))
        XCTAssertEqual(none.value, then.formatted(date: .abbreviated, time: .shortened))

        let broken = driver.status()
        broken.checking()
        broken.failed(NSError(domain: "SUSparkleErrorDomain", code: 2001))
        broken.cycleEnded(lastChecked: then, error: nil, staged: false)
        XCTAssertEqual(broken.phase, .failed)
        XCTAssertEqual(broken.menuEntry, .init(title: "Check for Updates…", isEnabled: true, action: .checkForUpdates))
        broken.perform(.checkForUpdates)
        XCTAssertEqual(broken.phase, .checking)

        let waiting = driver.status()
        waiting.found(version: "0.5", downloading: false)
        waiting.cycleEnded(lastChecked: then, error: nil, staged: false)
        XCTAssertEqual(waiting.phase, .available(version: "0.5"), "a found update waits for Install")
        waiting.dismissed(lastChecked: then)
        XCTAssertEqual(waiting.phase, .idle(lastChecked: then), "Sparkle withdrew it, so Install goes")
        XCTAssertFalse(waiting.canPerform(.installUpdate))
    }

    @MainActor
    func testARequestedRestartWaitsOnlyForTheCitationAndASecondBlockStagesAgain() {
        var citing = true, first = 0, second = 0
        let staged = StagedUpdate(canRestart: { !citing }, isIdle: { false }, defaults: TestDefaults(), interval: 3600)
        staged.stage { first += 1 }
        XCTAssertFalse(staged.request(), "a citation in progress holds even a requested restart")
        XCTAssertFalse(staged.installIfIdle())
        citing = false
        XCTAssertTrue(staged.installIfIdle(), "once asked for, the update need not wait for idle")
        XCTAssertEqual(first, 1)
        XCTAssertTrue(staged.restarting)
        staged.stage { second += 1 }
        XCTAssertFalse(staged.restarting, "Sparkle's next block, such as authorization, waits like the first")
        XCTAssertTrue(staged.installIfIdle())
        XCTAssertEqual([first, second], [1, 1])
        staged.finished(error: nil)
        staged.stage { first += 1 }
        XCTAssertFalse(staged.installIfIdle(), "a new update is not requested until the person asks")
    }

    @MainActor
    func testWithAutomaticUpdatesOffOnlyTheButtonInstallsAndItRetriesSoon() async throws {
        var citing = false, installs = 0
        let staged = StagedUpdate(canRestart: { !citing }, isIdle: { true }, defaults: TestDefaults(), interval: 3600)
        staged.quiet = false
        staged.stage { installs += 1 }
        try await Task.sleep(for: .milliseconds(100))
        XCTAssertEqual(installs, 0, "an idle Mac does not install when Keep Ibis up to date is off")
        citing = true
        XCTAssertFalse(staged.request())
        citing = false
        let deadline = ContinuousClock.now + .milliseconds(1500)
        while installs == 0, ContinuousClock.now < deadline {
            try await Task.sleep(for: .milliseconds(10))
        }
        XCTAssertEqual(installs, 1, "a requested restart applies within a second of the citation ending")
    }

    func testEachBuildFollowsItsOwnChannelUntilThePersonPicksTheOther() {
        let nightly = "https://ibiscite.org/updates/nightly/appcast-arm64.xml"
        let stable = "https://ibiscite.org/updates/stable/appcast-arm64.xml"
        XCTAssertEqual(FeedChannel.feed(nightly, for: "stable"), stable)
        XCTAssertEqual(FeedChannel.feed(stable, for: "nightly"), nightly)
        XCTAssertEqual(FeedChannel.feed(stable, for: "stable"), stable)
    }

    @MainActor
    func testGeneratedPolicyReplyReconcilesFailedChannelChangeWithoutWritingAgain() throws {
        var requests: [String] = []
        let status = UpdateStatus(phase: .idle(lastChecked: nil), automatic: true, check: { true },
                                  install: {}, restart: { true }, canRestart: { true },
                                  setAutomatic: { _ in XCTFail("Reconciliation must not write checks") },
                                  channel: "stable", setChannel: { requests.append($0) })
        status.channel = "nightly"
        XCTAssertEqual(status.channel, "stable")
        let frame = Data("""
            {"jsonrpc":"2.0","id":1,"result":{"available":false,"state":"never",
            "text":"","restart":false,"checks":false,"channel":"stable","interval_seconds":21600}}
            """.utf8)
        let reply = try EngineClient.reply(AppUpdatesMethod.self, id: 1, from: frame)
        status.applyPolicy(reply)
        status.reportPolicyFailure(true)
        XCTAssertEqual(requests, ["nightly"])
        XCTAssertEqual(status.channel, "stable")
        XCTAssertFalse(status.automatic)
        XCTAssertTrue(status.policyFailed)
        XCTAssertTrue(status.canPerform(.checkForUpdates))
    }

    @MainActor
    func testChoosingAChannelTellsTheUpdaterOnce() {
        var chosen: [String] = []
        let status = UpdateStatus(phase: .idle(lastChecked: nil), automatic: true, check: { true }, install: {},
                                  restart: { true }, canRestart: { true }, setAutomatic: { _ in },
                                  channel: "stable", setChannel: { chosen.append($0) })
        status.channel = "stable"
        status.channel = "nightly"
        XCTAssertEqual(chosen, ["nightly"])
    }

    @MainActor
    func testUpdatesRowsShowOnlyInBuildsWithAnUpdater() {
        let rows = SettingsDeclaration.pages.flatMap(\.groups).flatMap(\.rows).filter { $0.capability.rawValue == "updates" }
        XCTAssertEqual(Set(rows.map(\.id)), [.updates, .automaticUpdates, .updateChannel])
        let check = SettingsHit(page: .general, row: .updates)
        XCTAssertEqual(SettingsMatch(check, capabilities: SettingsCapabilities(updates: true))?.row.id, .updates)
        XCTAssertFalse(rows.contains(where: SettingsCapabilities().supports))
        XCTAssertTrue(rows.allSatisfy(SettingsCapabilities(updates: true).supports))
        let hit = SettingsHit(page: .general, row: SettingsDeclaration.automaticUpdates.id)
        XCTAssertNil(SettingsMatch(hit, capabilities: SettingsCapabilities()))
        XCTAssertEqual(SettingsMatch(hit, capabilities: SettingsCapabilities(updates: true))?.row.id, hit.row)
    }

    @MainActor
    func testTheMenuBarMenuShowsTheUpdaterBesideSettings() throws {
        _ = NSApplication.shared
        let driver = Driver()
        let status = driver.status(.ready(version: "0.5"))
        var performed: [StatusItemMenu.Action] = []
        let presenter = StatusItemMenu(snapshot: {
            .init(shortcut: nil, shortcutIssue: nil, secureInput: false, library: nil, paste: nil, pasteGranted: false)
        }, updateEntry: { status.menuEntry }, perform: { performed.append($0) })
        presenter.update()
        let titles = presenter.menu.items.map(\.title)
        let settings = try XCTUnwrap(titles.firstIndex(of: PickerWords.text(.appTraySettings)))
        XCTAssertEqual(titles[settings + 1], "Restart to Update")
        XCTAssertFalse(titles.contains(PickerWords.text(.about)))
        XCTAssertTrue(presenter.menu.items[settings + 2].isSeparatorItem)
        XCTAssertEqual(titles.last, PickerWords.text(.quit))
        // Help is one submenu, in the engine's order, as on Windows and GNOME.
        let help = try XCTUnwrap(presenter.menu.items[settings + 3].submenu)
        XCTAssertEqual(help.items.filter { !$0.isSeparatorItem }.map(\.title),
                       SettingsDeclaration.help.map { SettingsDeclaration.text($0.label) })
        let item = presenter.menu.items[settings + 1]
        XCTAssertTrue(item.isEnabled)
        XCTAssertTrue(NSApp.sendAction(try XCTUnwrap(item.action), to: item.target, from: item))
        XCTAssertEqual(performed, [.update(.restartToUpdate)])
    }
}
