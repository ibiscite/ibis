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
          file={Invented atlas:atlas.pdf:application/pdf}
        }
        """.write(to: library, atomically: true, encoding: .utf8)

        try fixture.identifyDaemon()
        let picker = fixture.client()
        _ = try await picker.open(.init(app: nil, file: library.path, language: .enUS, reload: nil,
                                       resume: nil, site: nil))
        let state = try await picker.typed("Invented Atlas")
        let row = try XCTUnwrap(state.sections.flatMap(\.rows).first { $0.title == "An Invented Atlas" })
        let source = LibrarySource(item: row.id, title: try XCTUnwrap(row.title), citeFingerprint: row.cite)
        let engine = LibraryEngine(binary: fixture.binary, file: library, configuration: fixture.configuration)

        let attachments = try await engine.attachments(of: source)
        let attachment = try XCTUnwrap(attachments.first)
        XCTAssertEqual(attachment.title, "Invented atlas")
        let search = LibraryPassageSearch(attachment: attachment, query: "brass LANTERN")
        let found = try await engine.find(search)
        XCTAssertEqual(found.matches.count, 1)
        let match = try XCTUnwrap(found.matches.first)
        let passage = match.passage
        XCTAssertEqual(passage.text, "Invented page that holds a brass lantern.")
        XCTAssertEqual(passage.pdfPage, 3)
        XCTAssertEqual(passage.citePage, "2")
        let page = try await engine.page(for: match)
        XCTAssertEqual(page, LibraryPDFPage(item: row.id, attachment: attachment.id, page: 3))
        let citation = try await engine.cite(match)
        XCTAssertEqual(citation, "(Lee, 2026, p. 2)")

        try atlasPDF(printedPages: false).write(to: pdf, options: .atomic)
        do {
            _ = try await engine.page(for: match)
            XCTFail("A replaced PDF must invalidate the earlier open request.")
        } catch LibraryEvidenceError.changed { }
        do {
            _ = try await engine.cite(match)
            XCTFail("A replaced PDF must invalidate the earlier passage.")
        } catch LibraryEvidenceError.changed { }

        let updated = try await engine.attachments(of: source)
        let unlabelled = try XCTUnwrap(updated.first)
        let newSearch = LibraryPassageSearch(attachment: unlabelled, query: search.query)
        let newResult = try await engine.find(newSearch)
        let newMatch = try XCTUnwrap(newResult.matches.first)
        XCTAssertNil(newMatch.passage.citePage)
        let unlabelledPage = try await engine.page(for: newMatch)
        XCTAssertEqual(unlabelledPage.page, 3)
        do {
            _ = try await engine.cite(newMatch)
            XCTFail("The file page must never substitute for an unknown printed page.")
        } catch LibraryEvidenceError.noPrintedPage { }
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
    for text in ["Invented preface.", "Invented chapter opening.", "Invented page that holds a brass lantern."] {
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
