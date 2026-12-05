import XCTest

/// Ibis records each clipboard write it makes, so no paste gives one back.
/// Swift writes the general clipboard only through `ibis_native_copy_text`.
final class ClipboardWriterTests: XCTestCase {
    func testSwiftNeverWritesTheGeneralClipboardDirectly() throws {
        let sources = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("Sources")
        let files = try XCTUnwrap(FileManager.default.enumerator(at: sources, includingPropertiesForKeys: nil))
        let write = try NSRegularExpression(
            pattern: #"NSPasteboard\s*\.\s*general\s*\.\s*(setString|setData|writeObjects|clearContents)\s*\("#)
        var checked = 0
        for case let file as URL in files where file.pathExtension == "swift" {
            let source = try String(contentsOf: file, encoding: .utf8)
            let found = write.firstMatch(in: source, range: NSRange(source.startIndex..., in: source))
            XCTAssertNil(found, "\(file.lastPathComponent) writes the general clipboard directly; use ibis_native_copy_text")
            checked += 1
        }
        XCTAssertGreaterThan(checked, 10)
    }
}
