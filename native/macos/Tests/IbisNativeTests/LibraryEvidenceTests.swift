import AppKit
import Foundation
import UniformTypeIdentifiers
import XCTest
@testable import IbisNative

final class LibraryEvidenceTests: XCTestCase {
    @MainActor
    func testPeekExpandsAtTheEngineSelectedPhysicalPage() async throws {
        let fixture = try Fixture()
        let adjacent = fixture.binary.deletingLastPathComponent().appendingPathComponent("libpdfium.dylib")
        if ProcessInfo.processInfo.environment["IBIS_PDFIUM"]?.isEmpty != false,
           !FileManager.default.fileExists(atPath: adjacent.path) {
            throw XCTSkip("Set IBIS_PDFIUM to the pinned Mac library for the debug engine.")
        }
        let pdf = fixture.root.appendingPathComponent("atlas.pdf")
        try inventedPDF(labeled: true, pages: ["Preface.", "A brass lantern.", "The atlas holds a brass lantern."]).write(to: pdf)
        let library = fixture.root.appendingPathComponent("Atlas.bib")
        try """
        @book{atlas2026,
          title={An Invented Atlas}, author={Lee, Ada}, year={2026},
          file={Invented companion:missing.pdf:application/pdf;Invented atlas:atlas.pdf:application/pdf}
        }
        """.write(to: library, atomically: true, encoding: .utf8)

        try fixture.identifyDaemon()
        let picker = PickerStore(engine: fixture.client(), file: library)
        picker.present(app: nil)
        defer { picker.dismiss() }
        try await eventually { picker.libraryReady }
        picker.type("Invented Atlas")
        try await eventually { picker.settled && picker.highlight != nil }
        let item = try XCTUnwrap(picker.highlight)
        let target = CitationTarget(item: item, occurrence: nil)
        picker.changeDetails(target, to: picker.details(for: target).with(locator: Locator(term: .page, value: "2")),
                             keepSearch: true)
        // The page added the reference, so the search target no longer names it.
        try await eventually { picker.settled && picker.details(for: item).locator?.value == "2" }
        picker.togglePeek()
        try await eventually { picker.settled && picker.renderedPeek != nil }

        let panel = PeekPanel()
        defer { panel.hide() }
        panel.show(picker.peekRow, rendered: picker.renderedPeek, beside: .zero, textSize: .default,
                   visibleFrame: { $0.visibleFrame }, store: picker)
        try await eventually { panel.hasReader }
        var handoff: PreviewOpenRequest?
        panel.expandPreview = { handoff = $0 }
        panel.openReader()
        let request = try XCTUnwrap(handoff)
        let anchor = try XCTUnwrap(request.handoff)
        XCTAssertEqual(anchor.place.page, 3)
        let reader = try await picker.previewClient.open(request)
        await picker.previewClient.close(reader.doc)
        XCTAssertEqual(reader.anchor, anchor)
        XCTAssertEqual(reader.openAt.page, 3)
        XCTAssertEqual(picker.query, "Invented Atlas")
    }

    func testTaggedPreviewRepliesDistinguishEmptyCancellationAndMalformedTiles() throws {
        let cases: [(String, PreviewWireReply)] = [
            (#"{"kind":"empty"}"#, .empty),
            (#"{"kind":"cancelled"}"#, .cancelled),
            (#"{"kind":"started","job":9}"#, .started(job: 9)),
        ]
        for (payload, expected) in cases {
            let frame = Data("""
                {"jsonrpc":"2.0","id":9,"result":\(payload)}
                """.utf8)
            XCTAssertEqual(try EngineClient.reply(PreviewTileMethod.self, id: 9, from: frame), expected)
        }
        let malformed = Data(#"{"jsonrpc":"2.0","id":9,"result":{"kind":"tile","value":{"path":"invented.rgba","width":32}}}"#.utf8)
        XCTAssertThrowsError(try EngineClient.reply(PreviewTileMethod.self, id: 9, from: malformed))
    }

    @MainActor
    func testDraggingAResultOffersOnlyThatReferenceAtTheShownRevision() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let picker = PickerStore(engine: fixture.client(), file: fixture.library)
        picker.present(app: fixture.opening.app)
        defer { picker.dismiss() }
        try await eventually { picker.settled && picker.libraryReady }
        picker.useFormatOnce("chicago-notes-bibliography")
        picker.type("north")
        picker.add()
        picker.type("bridges")
        try await eventually { picker.settled && picker.added.count == 1 && picker.highlight != nil }
        let id = try XCTUnwrap(picker.highlight)
        let revision = try XCTUnwrap(picker.state?.revision)
        let row = picker.citationDrag(item: id, revision: revision)
        let shelf = picker.citationDrag(revision: revision)
        for drag in [row, shelf] {
            XCTAssertTrue(drag.hasItemConformingToTypeIdentifier(UTType.html.identifier))
            XCTAssertTrue(drag.hasItemConformingToTypeIdentifier(UTType.rtf.identifier))
        }
        picker.toggleHighlighted()
        try await eventually { picker.settled && picker.added.count == 2 }
        XCTAssertTrue(picker.citationDrag(item: id, revision: revision).registeredTypeIdentifiers.isEmpty)
        let rowText = try await plainText(row)
        let shelfText = try await plainText(shelf)
        XCTAssertTrue(rowText.contains("Fen"))
        XCTAssertFalse(rowText.contains("Vale"))
        XCTAssertTrue(shelfText.contains("Vale"))
    }

    @MainActor
    private func plainText(_ drag: NSItemProvider) async throws -> String {
        let textData: Data = try await withCheckedThrowingContinuation { continuation in
            drag.loadDataRepresentation(forTypeIdentifier: UTType.utf8PlainText.identifier) { data, error in
                if let data { continuation.resume(returning: data) }
                else { continuation.resume(throwing: error ?? CocoaError(.fileReadUnknown)) }
            }
        }
        return String(decoding: textData, as: UTF8.self)
    }
}

/// One line of text on each page, optionally with a cover numbered i.
/// `wide` makes 16:9 slides.
func inventedPDF(wide: Bool = false, labeled: Bool = false, pages: [String]) -> Data {
    let numbering = labeled ? " /PageLabels << /Nums [0 << /S /r >> 1 << /S /D >>] >>" : ""
    let kids = pages.indices.map { "\(4 + 2 * $0) 0 R" }.joined(separator: " ")
    var objects = [
        "<< /Type /Catalog /Pages 2 0 R\(numbering) >>",
        "<< /Type /Pages /Count \(pages.count) /Kids [\(kids)] /MediaBox [0 0 \(wide ? "960 540" : "612 792")] >>",
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ]
    for text in pages {
        let content = objects.count + 2
        let stream = "BT /F1 12 Tf 72 \(wide ? 480 : 720) Td (\(text)) Tj ET\n"
        objects.append("<< /Type /Page /Parent 2 0 R /Contents \(content) 0 R /Resources << /Font << /F1 3 0 R >> >> >>")
        objects.append("<< /Length \(stream.utf8.count) >>\nstream\n\(stream)endstream")
    }
    var pdf = "%PDF-1.4\n"
    var entries = "0000000000 65535 f \n"
    for (index, object) in objects.enumerated() {
        entries += String(format: "%010d 00000 n \n", pdf.utf8.count)
        pdf += "\(index + 1) 0 obj\n\(object)\nendobj\n"
    }
    let offset = pdf.utf8.count
    pdf += "xref\n0 \(objects.count + 1)\n\(entries)trailer\n<< /Size \(objects.count + 1) /Root 1 0 R >>\n"
    pdf += "startxref\n\(offset)\n%%EOF\n"
    return Data(pdf.utf8)
}
