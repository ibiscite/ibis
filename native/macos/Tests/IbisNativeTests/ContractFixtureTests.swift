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
                    XCTAssertEqual(acknowledgement as? String, DeliveryAck.written.rawValue, file.lastPathComponent)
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
        func reply<M: PickerRPC>(_ method: M.Type) throws -> Any {
            try EngineClient.reply(method, id: turn.id, from: turn.frame)
        }
        guard let method = pickerMethods.first(where: { $0.name == turn.method }),
              let decoded = try reply(method) as? any Encodable else { throw UnknownMethod() }
        return decoded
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
