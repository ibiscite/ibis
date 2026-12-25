import CIbisNative
import XCTest
@testable import IbisNative

final class DiagnosticsTests: XCTestCase {
    @MainActor
    func testSettingsReadsCurrentUpdaterFacts() throws {
        let fixture = try Fixture()
        var current: UpdateFacts?
        let model = SettingsModel(engine: fixture.client(), updateFacts: { current }) { _ in }
        XCTAssertNil(model.diagnosticsFacts(shortcutRegistered: true).updates)
        current = UpdateFacts(lastFailure: nil, lastGrantCheck: nil, staged: true)
        XCTAssertEqual(model.diagnosticsFacts(shortcutRegistered: true).updates, current)
    }

    @MainActor
    func testDiagnosticsReturnsClipboardRefusal() {
        XCTAssertFalse(Diagnostics.copy("invented report", write: { _ in false }))
        XCTAssertTrue(Diagnostics.copy("invented report", write: { _ in true }))
    }

    func testTheDeliveryLogKeepsTheLatestDeliveriesNewestFirst() {
        var log = Diagnostics.DeliveryLog()
        for index in 0..<25 {
            log.record(app: "com.example.app\(index % 3)", result: IbisPasted)
        }
        log.record(app: nil, result: nil)
        XCTAssertEqual(log.entries.count, Diagnostics.DeliveryLog.limit)
        XCTAssertEqual(log.entries.first, DeliveryFact(app: "none", appVersion: nil, outcome: .failed))
        XCTAssertEqual(log.entries[1].app, "com.example.app0")
        XCTAssertEqual(log.entries.last?.app, "com.example.app0")
        var lookups: [String] = []
        let versioned = log.withVersions { app in
            lookups.append(app)
            return app == "com.example.app1" ? "14.2" : nil
        }
        XCTAssertEqual(Set(lookups), ["none", "com.example.app0", "com.example.app1", "com.example.app2"])
        XCTAssertEqual(lookups.count, 4, "each app is looked up once")
        XCTAssertEqual(versioned[3], DeliveryFact(app: "com.example.app1", appVersion: "14.2", outcome: .pasted))
    }

    func testEveryNativeOutcomeHasItsOwnCode() {
        let outcomes: [(IbisDelivery?, DeliveryOutcome)] = [
            (IbisPasted, .pasted), (IbisCopied, .copied), (IbisPasteOff, .pasteOff), (IbisNoTarget, .noTarget),
            (IbisCopyOnly, .copyOnly), (IbisTargetChanged, .targetChanged), (IbisSecureField, .secureField),
            (IbisSecureInput, .secureInput), (IbisPasteUnavailable, .pasteUnavailable),
            (IbisNoPermission, .noPermission), (IbisAccessibilityRequired, .accessibilityRequired),
            (IbisSelectionNotShown, .selectionNotShown), (IbisClipboardChanged, .clipboardChanged), (nil, .failed),
        ]
        for (result, outcome) in outcomes {
            XCTAssertEqual(Diagnostics.outcome(result), outcome)
        }
    }

    func testAConnectionFailureIsACodeNotAMessage() {
        XCTAssertEqual(Diagnostics.connectionCode(LinkError.noEngine), "noEngine")
        let error = NSError(domain: NSPOSIXErrorDomain, code: 2,
                            userInfo: [NSLocalizedDescriptionKey: "/Users/someone/Library/ibis.sock is missing"])
        XCTAssertEqual(Diagnostics.connectionCode(error), "NSPOSIXErrorDomain.2")
    }

    func testTheShellSendsOnlyItsFactsAndAReportWithoutAnEngineStillHasThem() throws {
        var log = Diagnostics.DeliveryLog()
        log.record(app: "com.example.writer", result: IbisSecureInput)
        let facts = ShellFacts(appBuild: "7", appVersion: "0.0.1", deliveries: nil, lastConnectionError: nil,
                               osVersion: "26.1", pastePermission: true, secureInput: false,
                               shortcutRegistered: true, system: .macos, updates: nil)
            .with(connectionError: "noEngine", deliveries: log.withVersions { _ in "14.2" })
        let request = try JSONSerialization.jsonObject(with: JSONEncoder().encode(DiagnosticsRequest(shell: facts)))
        let shell = try XCTUnwrap((request as? [String: Any])?["shell"] as? [String: Any])
        XCTAssertEqual(Set(shell.keys), ["system", "app_version", "app_build", "os_version", "last_connection_error",
                                         "paste_permission", "secure_input", "shortcut_registered", "deliveries"])
        XCTAssertEqual(shell["deliveries"] as? [[String: String]],
                       [["app": "com.example.writer", "app_version": "14.2", "outcome": "secure-input"]])
        // The engine's own lines, linked into the app, with the updater facts
        // and every value that is not an identifier redacted.
        XCTAssertEqual(Diagnostics.unreachable(facts), """
        Ibis diagnostics
        engine: unreachable
        app: macos 0.0.1 build 7, system 26.1
        last connection error: noEngine
        paste permission: granted
        secure input: off
        shortcut: registered
        updates: not available in this build
        deliveries (newest first):
          com.example.writer 14.2: secure-input

        """)
        let hostile = ShellFacts(appBuild: "7", appVersion: "0.0.1", deliveries: nil,
                                 lastConnectionError: "/Users/someone/Library/ibis.sock", osVersion: "26.1",
                                 pastePermission: nil, secureInput: nil, shortcutRegistered: nil, system: .macos,
                                 updates: UpdateFacts(lastFailure: nil, lastGrantCheck: nil, staged: true))
        let text = Diagnostics.unreachable(hostile)
        XCTAssertTrue(text.contains("last connection error: redacted\n"), text)
        XCTAssertTrue(text.contains("updates: staged\n"), text)
        XCTAssertFalse(text.contains("/Users/"), text)
    }

    @MainActor
    func testTheUpdaterFactsComeFromWhatTheUpdaterRecorded() throws {
        let defaults = MemoryPreferences()
        XCTAssertEqual(UpdateFacts.current(staged: false, defaults: defaults),
                       UpdateFacts(lastFailure: nil, lastGrantCheck: nil, staged: false))

        let at = Date(timeIntervalSince1970: 1_764_000_000)
        StagedUpdate(canRestart: { false }, isIdle: { false }, defaults: defaults)
            .failed(NSError(domain: "SUSparkleErrorDomain", code: 2001,
                            userInfo: [NSLocalizedDescriptionKey: "/Users/someone/Downloads/Ibis.dmg"]), now: at)
        UpdateRelaunch.mark(defaults: defaults, build: "100", now: at, granted: true)
        _ = UpdateRelaunch.consume(defaults: defaults, build: "101", now: at, granted: false)
        XCTAssertEqual(UpdateFacts.current(staged: true, defaults: defaults), UpdateFacts(
            lastFailure: UpdateFailure(atMs: 1_764_000_000_000, code: 2001, domain: "SUSparkleErrorDomain"),
            lastGrantCheck: UpdateGrantCheck(after: false, atMs: 1_764_000_000_000, before: true,
                                             fromBuild: "100", toBuild: "101"),
            staged: true))
    }
}
