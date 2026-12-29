import AppKit
import UniformTypeIdentifiers
import XCTest
@testable import IbisNative

final class PickerFileSharingTests: XCTestCase {
    @MainActor
    func testRowFileActionsUseTheResolvedLocalFile() async throws {
        let fixture = try Fixture()
        let pdf = fixture.root.appendingPathComponent("Invented atlas.pdf")
        var page = CGRect(x: 0, y: 0, width: 200, height: 200)
        let context = try XCTUnwrap(CGContext(pdf as CFURL, mediaBox: &page, nil))
        context.beginPDFPage(nil)
        context.endPDFPage()
        context.closePDF()
        let library = fixture.root.appendingPathComponent("Invented Atlas.bib")
        try """
        @book{atlas, title={Invented Atlas}, author={Lee, Ada}, year={2026},
          file={Invented atlas:Invented atlas.pdf:application/pdf}
        }
        @book{lanterns, title={Invented Lanterns}, author={Vale, Mira}, year={2024}}
        """.write(to: library, atomically: true, encoding: .utf8)
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let opened = try await engine.openWhenRead(fixture.request(for: library))
        func paper(_ query: String, _ number: UInt64) async throws -> PickerPeek {
            let scene = try await engine.find(query, in: opened.revision, number: number)
            try await engine.press("cmd-Peek", in: scene)
            let result = try await engine.draw(in: opened.revision, after: scene.number) { $0.panel != nil }
            guard case let .paper(_, close, item, paper) = result.panel else { throw LinkError.changed }
            XCTAssertEqual(item, scene.citation?.references.first?.item)
            try await engine.press(close, in: result)
            _ = try await engine.draw(in: opened.revision, after: result.number) { $0.panel == nil }
            return paper
        }
        let atlas = try await paper("atlas", 1)
        let lanterns = try await paper("lanterns", 2)
        XCTAssertNil(lanterns.fileUri)
        let resolved = try XCTUnwrap(atlas.fileUri.flatMap(URL.init(string:)))
        XCTAssertEqual(resolved.standardizedFileURL, pdf.standardizedFileURL)
        let pasteboard = NSPasteboard.withUniqueName()
        defer { pasteboard.releaseGlobally() }
        XCTAssertTrue(FileSharingPicker.copy(resolved, to: pasteboard))
        let copied = pasteboard.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL]
        XCTAssertEqual(copied?.map(\.standardizedFileURL), [pdf.standardizedFileURL])

        XCTAssertEqual(try Data(contentsOf: resolved), try Data(contentsOf: pdf))
    }
}
