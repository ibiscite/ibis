import Foundation
import XCTest
@testable import IbisNative

/// Every shell turn the daemon tests capture into `target/shell-replies`
/// decodes through the client's own reply decoder, and every value it holds
/// survives decoding. `scripts/native-macos.sh test` captures them first.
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

    private static let folder = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().appendingPathComponent("target/shell-replies")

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
        case PickerCapturePolicyMethod.name: return try reply(PickerCapturePolicyMethod.self)
        case PickerOpenMethod.name: return try reply(PickerOpenMethod.self)
        case PickerPracticeOpenMethod.name: return try reply(PickerPracticeOpenMethod.self)
        case PickerPracticeMethod.name: return try reply(PickerPracticeMethod.self)
        case PickerActMethod.name: return try reply(PickerActMethod.self)
        case PickerFormatMethod.name: return try reply(PickerFormatMethod.self)
        case PickerChangeFormatMethod.name: return try reply(PickerChangeFormatMethod.self)
        case PickerFormsMethod.name: return try reply(PickerFormsMethod.self)
        case PickerDeliverMethod.name: return try reply(PickerDeliverMethod.self)
        case SettingsReadMethod.name: return try reply(SettingsReadMethod.self)
        case SettingsChangeMethod.name: return try reply(SettingsChangeMethod.self)
        case SettingsAiMethod.name: return try reply(SettingsAiMethod.self)
        case SettingsAiChangeMethod.name: return try reply(SettingsAiChangeMethod.self)
        case SettingsSearchMethod.name: return try reply(SettingsSearchMethod.self)
        case DiagnosticsReportMethod.name: return try reply(DiagnosticsReportMethod.self)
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

    func testAISettingsUseObservedAppsAndCatalogueActions() throws {
        let turns = try turns().filter { $0.file == "settings-ai.json" }
        XCTAssertEqual(turns.count, 4)
        let read = try XCTUnwrap(turns.first)
        let result = try EngineClient.reply(SettingsAiMethod.self, id: read.id, from: read.frame)
        let cursor = try XCTUnwrap(result.apps.first { $0.app == .cursor })
        XCTAssertEqual(cursor.state, .notConnected)
        XCTAssertNil(result.apps.first { $0.app == .chatgpt })
        let matches = SettingsMatch.search("Cursor")
        let match = try XCTUnwrap(matches.first)
        XCTAssertEqual(match.pane, .ai)
        XCTAssertEqual(match.title, "Cursor")
        XCTAssertEqual(match.row.binding, .aiApp(app: cursor.app))
        guard case let .aiApp(states) = match.row.control else { return XCTFail("Cursor needs an AI app control") }
        let missing = try XCTUnwrap(states.first { $0.id == cursor.state })
        XCTAssertEqual(SettingsDeclaration.text(missing.text), "Not connected")
        let connect = try XCTUnwrap(missing.action)
        XCTAssertEqual(connect.operation, .connect)
        XCTAssertEqual(SettingsDeclaration.text(connect.label), "Connect")

        let replies = try turns.dropFirst().map {
            try EngineClient.reply(SettingsAiChangeMethod.self, id: $0.id, from: $0.frame)
        }
        XCTAssertEqual(replies.map(\.outcome), [
            "Connected. Start a new session in Cursor.",
            "The app’s settings changed. Review the current connection before trying again.",
            "Removed. Start a new session in Cursor.",
        ])
        let connected = try XCTUnwrap(replies.first?.apps.first { $0.app == .cursor })
        XCTAssertEqual(connected.state, .connected)
        XCTAssertNotEqual(connected.revision, cursor.revision)
        let remove = try XCTUnwrap(states.first { $0.id == connected.state }?.action)
        XCTAssertEqual(remove.operation, .remove)
        XCTAssertEqual(SettingsDeclaration.text(remove.label), "Remove")
        XCTAssertNotNil(SettingsMatch.search("Claude Code").first { $0.title == "Claude Code" })
        XCTAssertTrue(SettingsPane.ai.page.groups.last?.rows.contains {
            $0.binding == .action(key: .copyAiSetup)
        } == true)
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
        XCTAssertEqual(delivered.text, "[@lantern; @bridge]")
        XCTAssertFalse(delivered.paste)
        let after = try reply(PickerActMethod.self, "picker-deliver.json", turn: 1)
        XCTAssertEqual(after.citation.count, 1)
        let practice = try reply(PickerPracticeMethod.self, "picker-practice.complete.json")
        XCTAssertEqual(practice.completed, "(Vale, 2024) [Sample]")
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
