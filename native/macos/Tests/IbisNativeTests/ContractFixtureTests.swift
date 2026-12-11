import Foundation
import XCTest
@testable import IbisNative

/// Every shell turn the daemon tests capture into `target/shell-replies`
/// decodes through the client's own reply decoder, and every value it holds
/// survives decoding. CI can supply the same run's checked capture.
final class ContractFixtureTests: XCTestCase {
    private struct UnknownMethod: Error {}

    private struct MissingCapture: LocalizedError {
        var errorDescription: String? {
            "no captured shell replies; run cargo test -p ibis --locked --test daemon shell_replies"
        }
    }

    /// One request and the engine's reply, from a transcript of the frames in wire order.
    private struct Turn {
        let file: String
        let index: Int
        let method: String
        let id: UInt64
        let frame: Data
        let reply: [String: Any]

        var name: String { "\(file) turn \(index)" }
    }

    private static let folder: URL = {
        if let path = ProcessInfo.processInfo.environment["IBIS_SHELL_REPLIES_DIR"], !path.isEmpty {
            return URL(fileURLWithPath: path, isDirectory: true)
        }
        return URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().appendingPathComponent("target/shell-replies")
    }()

    private func turns() throws -> [Turn] {
        guard FileManager.default.fileExists(atPath: Self.folder.path) else { throw MissingCapture() }
        let files = try FileManager.default.contentsOfDirectory(at: Self.folder, includingPropertiesForKeys: nil)
            .filter { $0.pathExtension == "json" }
            .sorted { $0.lastPathComponent < $1.lastPathComponent }
        if files.isEmpty { throw MissingCapture() }
        return try files.flatMap { file in
            let fixture = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: file)) as? [String: Any])
            var frames = try XCTUnwrap(fixture["transcript"] as? [[String: Any]])[...]
            var turns: [Turn] = []
            while let shell = frames.popFirst() {
                let request = try XCTUnwrap(shell["shell"] as? [String: Any], file.lastPathComponent)
                let reply = try XCTUnwrap(frames.popFirst()?["engine"] as? [String: Any], file.lastPathComponent)
                let method = try XCTUnwrap(request["method"] as? String)
                if method == PickerDeliverMethod.name, reply["result"] != nil {
                    // The shell acknowledges a grant once its write is done, as `deliver` sends it.
                    let acknowledgement = try XCTUnwrap(frames.popFirst()?["shell"])
                    XCTAssertEqual(acknowledgement as? Bool, true, file.lastPathComponent)
                }
                turns.append(Turn(file: file.lastPathComponent, index: turns.count, method: method,
                                  id: try XCTUnwrap(request["id"] as? NSNumber).uint64Value,
                                  frame: try JSONSerialization.data(withJSONObject: reply), reply: reply))
            }
            return turns
        }
    }

    /// The generated reply type for each shell method; a file for any other method fails.
    private func decode(_ turn: Turn) throws -> any Encodable {
        func reply<M: PickerRPC>(_ method: M.Type) throws -> M.Reply {
            try EngineClient.reply(method, id: turn.id, from: turn.frame)
        }
        switch turn.method {
        case PickerHelloMethod.name: return try reply(PickerHelloMethod.self)
        case PickerCapturePolicyMethod.name: return try reply(PickerCapturePolicyMethod.self)
        case PickerOpenMethod.name: return try reply(PickerOpenMethod.self)
        case PickerEditorWaitMethod.name: return try reply(PickerEditorWaitMethod.self)
        case PickerWaitLibraryMethod.name: return try reply(PickerWaitLibraryMethod.self)
        case PickerPracticeOpenMethod.name: return try reply(PickerPracticeOpenMethod.self)
        case PickerPracticeMethod.name: return try reply(PickerPracticeMethod.self)
        case PickerActMethod.name: return try reply(PickerActMethod.self)
        case PickerFormatMethod.name: return try reply(PickerFormatMethod.self)
        case PickerFormatMenuMethod.name: return try reply(PickerFormatMenuMethod.self)
        case PickerFormatPreviewMethod.name: return try reply(PickerFormatPreviewMethod.self)
        case PickerWhyFormatMethod.name: return try reply(PickerWhyFormatMethod.self)
        case PickerPeekMethod.name: return try reply(PickerPeekMethod.self)
        case PickerPdfPlaceMethod.name: return try reply(PickerPdfPlaceMethod.self)
        case PickerChangeFormatMethod.name: return try reply(PickerChangeFormatMethod.self)
        case PickerFormsMethod.name: return try reply(PickerFormsMethod.self)
        case PickerDeliverMethod.name: return try reply(PickerDeliverMethod.self)
        case PickerDeliveryReceiptMethod.name: return try reply(PickerDeliveryReceiptMethod.self)
        case BibRunMethod.name: return try reply(BibRunMethod.self)
        case PickerProjectUndoMethod.name: return try reply(PickerProjectUndoMethod.self)
        case BibRunMethod.name: return try reply(BibRunMethod.self)
        case SettingsReadMethod.name: return try reply(SettingsReadMethod.self)
        case SettingsChangeMethod.name: return try reply(SettingsChangeMethod.self)
        case SettingsAiMethod.name: return try reply(SettingsAiMethod.self)
        case SettingsAiChangeMethod.name: return try reply(SettingsAiChangeMethod.self)
        case SystemActionMethod.name: return try reply(SystemActionMethod.self)
        case SystemReferenceChangeMethod.name: return try reply(SystemReferenceChangeMethod.self)
        case SystemSpotlightChangeMethod.name: return try reply(SystemSpotlightChangeMethod.self)
        case SystemMaintenanceMethod.name: return try reply(SystemMaintenanceMethod.self)
        case SettingsSearchMethod.name: return try reply(SettingsSearchMethod.self)
        case SettingsFileMethod.name: return try reply(SettingsFileMethod.self)
        case AppUpdatesMethod.name: return try reply(AppUpdatesMethod.self)
        case SettingsCatalogueMethod.name: return try reply(SettingsCatalogueMethod.self)
        case SettingsDetailMethod.name: return try reply(SettingsDetailMethod.self)
        case SettingsLicencesMethod.name: return try reply(SettingsLicencesMethod.self)
        case SettingsImportMethod.name: return try reply(SettingsImportMethod.self)
        case SettingsExportMethod.name: return try reply(SettingsExportMethod.self)
        case WelcomeLookupMethod.name: return try reply(WelcomeLookupMethod.self)
        case DiagnosticsReportMethod.name: return try reply(DiagnosticsReportMethod.self)
        case HomeModelMethod.name: return try reply(HomeModelMethod.self)
        case HomeStartMethod.name: return try reply(HomeStartMethod.self)
        case HomePollMethod.name: return try reply(HomePollMethod.self)
        case HomeCancelMethod.name: return try reply(HomeCancelMethod.self)
        default: throw UnknownMethod()
        }
    }

    func testEveryShellReplyDecodesWithEveryValue() throws {
        let turns = try turns()
        XCTAssertFalse(turns.isEmpty)
        for turn in turns {
            if let error = turn.reply["error"] as? [String: Any] {
                XCTAssertThrowsError(try decode(turn), turn.name) { thrown in
                    let rejected = thrown as? EngineClient.Rejected
                    XCTAssertEqual(rejected?.code, error["code"] as? Int, turn.name)
                }
                continue
            }
            let decoded: any Encodable
            do {
                decoded = try decode(turn)
            } catch is UnknownMethod {
                XCTFail("\(turn.name): no generated reply type for \(turn.method)")
                continue
            }
            let written = try JSONSerialization.jsonObject(with: JSONEncoder().encode(decoded))
            XCTAssertEqual(try canonical(written), try canonical(XCTUnwrap(turn.reply["result"])), turn.name)
        }
    }

    func testShellRepliesDecodeToTheInventedLibrary() throws {
        let turns = Dictionary(uniqueKeysWithValues: try turns().map { ($0.name, $0) })
        func reply<M: PickerRPC>(_ method: M.Type, _ file: String, turn index: Int = 0) throws -> M.Reply {
            let turn = try XCTUnwrap(turns["\(file) turn \(index)"], file)
            return try EngineClient.reply(method, id: turn.id, from: turn.frame)
        }
        func refusal<M: PickerRPC>(_ method: M.Type, _ file: String) -> Int? {
            do {
                _ = try reply(method, file)
                return nil
            } catch {
                return (error as? EngineClient.Rejected)?.code
            }
        }
        let settings = try reply(SettingsChangeMethod.self, "settings-change.choose-file.json")
        XCTAssertEqual(settings.libraries.first?.name, "invented.bib")
        XCTAssertTrue(settings.libraries.first?.file?.hasSuffix("invented.bib") == true)
        XCTAssertFalse(settings.version.isEmpty)
        let opened = try reply(PickerOpenMethod.self, "picker-open.json")
        XCTAssertEqual(opened.libraries.first?.condition, .ready)
        let both = try reply(PickerActMethod.self, "picker-act.type-more.json")
        XCTAssertEqual(both.citation.count, 2)
        XCTAssertEqual(both.citation.first?.row.title, "Invented Lantern")
        let delivered = try reply(PickerDeliverMethod.self, "picker-deliver.json")
        // The invented app's default format follows the engine that recorded the capture.
        XCTAssertTrue(["[@lantern; @bridge]", "(Fen & Oro, 2024; Vale, 2026)"].contains(delivered.text), delivered.text)
        XCTAssertEqual(delivered.plan.action, .copy)
        let receipt = try reply(PickerDeliveryReceiptMethod.self, "picker-delivery-receipt.json")
        XCTAssertEqual(receipt.effect, .pasteSent)
        XCTAssertEqual(receipt.text, "Paste sent to \u{2068}Invented Writer\u{2069}.")
        let after = try reply(PickerActMethod.self, "picker-deliver.json", turn: 1)
        XCTAssertEqual(after.citation.count, 1)
        let practice = try reply(PickerPracticeMethod.self, "picker-practice.complete.json")
        XCTAssertEqual(practice.completed, "(Shannon, 1948) [Sample]")
        XCTAssertEqual(refusal(PickerPracticeMethod.self, "picker-practice.refused.json"), -32602)
        XCTAssertEqual(refusal(PickerActMethod.self, "picker-act.refused-in-practice.json"), -32601)
        XCTAssertEqual(refusal(SettingsChangeMethod.self, "settings-change.refused.json"), -32005)
        XCTAssertEqual(refusal(PickerDeliverMethod.self, "picker-deliver.refused.json"), -32800)
        XCTAssertEqual(refusal(PickerFormsMethod.self, "picker-forms.refused.json"), -32800)
    }

    /// Sorted JSON without null members: Swift leaves an absent optional out.
    private func canonical(_ value: Any) throws -> String {
        func strip(_ value: Any) -> Any {
            switch value {
            case let object as [String: Any]: object.filter { !($0.value is NSNull) }.mapValues(strip)
            case let array as [Any]: array.map(strip)
            default: value
            }
        }
        let data = try JSONSerialization.data(withJSONObject: strip(value), options: [.sortedKeys, .fragmentsAllowed])
        return String(decoding: data, as: UTF8.self)
    }
}
