import Foundation
import XCTest
@testable import IbisNative

final class LibraryEvidenceTests: XCTestCase {
    @MainActor
    func testOnePassageSuppliesThePhysicalPageAndPrintedCitation() async throws {
        let fixture = try Fixture()
        let pdf = fixture.root.appendingPathComponent("atlas.pdf")
        try atlasPDF(printedPages: true).write(to: pdf)
        let library = fixture.root.appendingPathComponent("Atlas.bib")
        try """
        @book{atlas2026,
          title={An Invented Atlas}, author={Lee, Ada}, year={2026},
          file={Invented companion:missing.pdf:application/pdf;Invented atlas:atlas.pdf:application/pdf}
        }
        """.write(to: library, atomically: true, encoding: .utf8)

        try fixture.identifyDaemon()
        var delivery: PickerDeliverResult?
        let picker = PickerStore(engine: fixture.client(), file: library, writeCitation: {
            delivery = $0
            return 0
        })
        picker.present(app: nil)
        try await eventually { picker.libraryReady }
        picker.type("Invented Atlas")
        try await eventually {
            picker.settled && picker.librarySelection?.source.title == "An Invented Atlas"
        }
        let selected = try XCTUnwrap(picker.librarySelection)
        XCTAssertEqual(selected.file, library)
        let source = selected.source
        let engine = LibraryEngine(binary: fixture.binary, file: selected.file, configuration: fixture.configuration)

        let attachments = try await engine.attachments(of: source)
        XCTAssertEqual(attachments.count, 2)
        let missing = try XCTUnwrap(attachments.first { $0.title == "Invented companion" })
        XCTAssertEqual(missing.text, .missing)
        XCTAssertFalse(missing.text.canSearch)
        let attachment = try XCTUnwrap(attachments.first { $0.title == "Invented atlas" })
        XCTAssertEqual(attachment.text, .available)
        let grouped = try await engine.find(.init(attachment: attachment, query: "brass LANTERN"))
        XCTAssertEqual(grouped.matches.map(\.passage.pdfPage), [2, 3])
        XCTAssertEqual(grouped.matches.map(\.passage.citePage), ["1", "2"])
        let first = try XCTUnwrap(grouped.matches.first)
        let firstPreview = try await engine.preview(first)
        XCTAssertEqual(firstPreview.pdfPage, 2)
        XCTAssertEqual(firstPreview.text, "Invented chapter opening with a brass lantern.")
        let firstCitation = try await engine.quote(first)
        XCTAssertEqual(firstCitation.text, "“brass lantern” (Lee, 2026, p. 1)")

        let search = LibraryPassageSearch(attachment: attachment, query: "holds a brass LANTERN")
        let found = try await engine.find(search)
        XCTAssertEqual(found.matches.count, 1)
        let match = try XCTUnwrap(found.matches.first)
        let passage = match.passage
        XCTAssertEqual(passage.text, "Invented page that holds a brass lantern.")
        XCTAssertEqual(passage.pdfPage, 3)
        XCTAssertEqual(passage.citePage, "2")
        let page = try await engine.preview(match)
        XCTAssertEqual(page.pdfPage, 3)
        XCTAssertEqual(page.citePage, "2")
        XCTAssertEqual(page.text, passage.text)
        let citation = try await engine.quote(match)
        XCTAssertEqual(citation.text, "“holds a brass lantern” (Lee, 2026, p. 2)")
        XCTAssertEqual(citation.notice, "Found on PDF page 3, printed page 2.")

        picker.togglePeek()
        try await eventually { picker.renderedPeek?.pdf != nil }
        let preview = try XCTUnwrap(picker.renderedPeek?.pdf)
        XCTAssertEqual(URL(string: preview.uri)?.standardizedFileURL, pdf.standardizedFileURL)
        XCTAssertEqual(preview.attachment, attachment.id)
        let row = try XCTUnwrap(picker.peekRow)
        let reader = try XCTUnwrap(PeekPDFReader(row: row, source: preview, store: picker))
        reader.setLocator("2")
        XCTAssertEqual(reader.printedPage, "2")
        try await eventually { picker.settled && picker.screen?.preview?.text.contains("p. 2") == true }
        XCTAssertEqual(picker.query, "Invented Atlas")
        XCTAssertEqual(picker.state?.query, picker.query)
        let drag = try XCTUnwrap(picker.citationDrag)
        // A plain citation drags as plain text, as Enter pastes it (#2788).
        XCTAssertNil(drag.html)
        XCTAssertNil(drag.rtf)
        reader.cite()
        try await eventually { delivery != nil && !picker.isDelivering }
        XCTAssertEqual(delivery?.text, drag.text)
        XCTAssertEqual(delivery?.html, drag.html)
        XCTAssertEqual(delivery?.rtf, drag.rtf)

        let oldSource = LibrarySource(item: source.item, title: source.title, citeFingerprint: String(repeating: "0", count: 64))
        let oldAttachments = try await engine.attachments(of: oldSource)
        let oldAttachment = try XCTUnwrap(oldAttachments.first { $0.text.canSearch })
        let oldMatch = try await engine.find(.init(attachment: oldAttachment, query: search.query))
        do {
            _ = try await engine.quote(XCTUnwrap(oldMatch.matches.first))
            XCTFail("An obsolete picker fingerprint must require opening the reference again.")
        } catch LibraryEvidenceError.referenceChanged { }

        try atlasPDF(printedPages: false).write(to: pdf, options: .atomic)
        do {
            _ = try await engine.preview(match)
            XCTFail("A replaced PDF must invalidate the earlier page preview.")
        } catch LibraryEvidenceError.changed { }
        do {
            _ = try await engine.quote(match)
            XCTFail("A replaced PDF must invalidate the earlier passage.")
        } catch LibraryEvidenceError.changed { }

        let updated = try await engine.attachments(of: source)
        let unlabelled = try XCTUnwrap(updated.first { $0.text.canSearch })
        let newSearch = LibraryPassageSearch(attachment: unlabelled, query: search.query)
        let newResult = try await engine.find(newSearch)
        let newMatch = try XCTUnwrap(newResult.matches.first)
        XCTAssertNil(newMatch.passage.citePage)
        let unlabelledPage = try await engine.preview(newMatch)
        XCTAssertEqual(unlabelledPage.pdfPage, 3)
        let unknown = try await engine.quote(newMatch)
        XCTAssertNil(unknown.text)
        XCTAssertEqual(unknown.notice, "Found on PDF page 3. Check the printed page before citing.")
        let confirmed = try await engine.quote(newMatch, page: "417")
        XCTAssertEqual(confirmed.text, "“holds a brass lantern” (Lee, 2026, p. 417)")

        try FileManager.default.removeItem(at: pdf)
        do {
            _ = try await engine.preview(newMatch)
            XCTFail("Removing the PDF must invalidate its displayed evidence.")
        } catch LibraryEvidenceError.changed { }
        let afterRemoval = try await engine.attachments(of: source)
        XCTAssertEqual(afterRemoval.map(\.text), [.missing, .missing])
        XCTAssertEqual(afterRemoval.compactMap(\.title).sorted(), ["Invented atlas", "Invented companion"])
    }
}

/// A cover numbered i, followed by physical pages 2 and 3 labeled 1 and 2.
private func atlasPDF(printedPages: Bool) -> Data {
    let numbering = printedPages ? " /PageLabels << /Nums [0 << /S /r >> 1 << /S /D >>] >>" : ""
    var objects = [
        "<< /Type /Catalog /Pages 2 0 R\(numbering) >>",
        "<< /Type /Pages /Count 3 /Kids [4 0 R 6 0 R 8 0 R] /MediaBox [0 0 612 792] >>",
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ]
    for text in ["Invented preface.", "Invented chapter opening with a brass lantern.", "Invented page that holds a brass lantern."] {
        let content = objects.count + 2
        let stream = "BT /F1 12 Tf 72 720 Td (\(text)) Tj ET\n"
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
