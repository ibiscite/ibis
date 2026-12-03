import XCTest

/// Ibis records each clipboard write it makes, so no paste gives one back.
/// Swift writes only through `ibis_native_copy_text`.
final class ClipboardWriterTests: XCTestCase {
    func testSwiftNeverWritesTheClipboardDirectly() throws {
        let sources = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("Sources")
        let files = try XCTUnwrap(FileManager.default.enumerator(at: sources, includingPropertiesForKeys: nil))
        let writes = ["clearContents(", "setString(", "setData(", "writeObjects(", "declareTypes(", "setPropertyList("]
        var checked = 0
        for case let file as URL in files where file.pathExtension == "swift" {
            let source = try String(contentsOf: file, encoding: .utf8)
            for write in writes {
                XCTAssertFalse(source.contains(".\(write)"),
                               "\(file.lastPathComponent) writes the clipboard with \(write); use ibis_native_copy_text")
            }
            checked += 1
        }
        XCTAssertGreaterThan(checked, 10)
    }
}
