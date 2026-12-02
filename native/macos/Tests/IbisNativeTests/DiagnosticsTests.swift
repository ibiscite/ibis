import CIbisNative
import XCTest
@testable import IbisNative

final class DiagnosticsTests: XCTestCase {
    func testTheDeliveryLogKeepsTheLatestDeliveriesNewestFirst() {
        var log = Diagnostics.DeliveryLog()
        for index in 0..<25 {
            log.record(app: "com.example.app\(index)", version: "1.\(index)", result: IbisPasted)
        }
        log.record(app: nil, version: nil, result: nil)
        XCTAssertEqual(log.entries.count, Diagnostics.DeliveryLog.limit)
        XCTAssertEqual(log.entries.first, DeliveryFact(app: "none", appVersion: nil, outcome: .failed))
        XCTAssertEqual(log.entries[1].app, "com.example.app24")
        XCTAssertEqual(log.entries.last?.app, "com.example.app6")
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
        XCTAssertEqual(Diagnostics.connectionCode(DaemonError.noEngine), "noEngine")
        let error = NSError(domain: NSPOSIXErrorDomain, code: 2,
                            userInfo: [NSLocalizedDescriptionKey: "/Users/someone/Library/ibis.sock is missing"])
        XCTAssertEqual(Diagnostics.connectionCode(error), "NSPOSIXErrorDomain.2")
    }

    func testTheShellSendsOnlyItsFactsAndAReportWithoutAnEngineStillHasThem() throws {
        var log = Diagnostics.DeliveryLog()
        log.record(app: "com.example.writer", version: "14.2", result: IbisSecureInput)
        let facts = ShellFacts(appBuild: "7", appVersion: "0.0.1", deliveries: nil, lastConnectionError: nil,
                               osVersion: "26.1", pastePermission: true, secureInput: false,
                               shortcutRegistered: true, system: .macos, updates: nil)
            .with(connectionError: "noEngine", deliveries: log.entries)
        let request = try JSONSerialization.jsonObject(with: JSONEncoder().encode(DiagnosticsRequest(shell: facts)))
        let shell = try XCTUnwrap((request as? [String: Any])?["shell"] as? [String: Any])
        XCTAssertEqual(Set(shell.keys), ["system", "app_version", "app_build", "os_version", "last_connection_error",
                                         "paste_permission", "secure_input", "shortcut_registered", "deliveries"])
        XCTAssertEqual(shell["deliveries"] as? [[String: String]],
                       [["app": "com.example.writer", "app_version": "14.2", "outcome": "secure-input"]])
        XCTAssertEqual(Diagnostics.unreachable(facts), """
        Ibis diagnostics
        engine: unreachable
        app: macos 0.0.1 build 7, system 26.1
        last connection error: noEngine
        paste permission: granted
        secure input: off
        shortcut: registered

        """)
    }
}
