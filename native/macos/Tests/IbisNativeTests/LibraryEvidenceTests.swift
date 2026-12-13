import Foundation
import XCTest
@testable import IbisNative

final class LibraryEvidenceTests: XCTestCase {
    @MainActor
    func testPeekCitesTheSamePrintedPageAsTheCitationDrag() async throws {
        let fixture = try Fixture()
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
        var delivery: PickerDeliverResult?
        let picker = PickerStore(engine: fixture.client(), file: library, writeCitation: {
            delivery = $0
            return 0
        }, legacyPeekPDF: true)
        picker.present(app: nil)
        try await eventually { picker.libraryReady }
        picker.type("Invented Atlas")
        try await eventually {
            picker.settled && picker.librarySelection?.source.title == "An Invented Atlas"
        }
        let selected = try XCTUnwrap(picker.librarySelection)
        XCTAssertEqual(selected.file, library)

        picker.togglePeek()
        try await eventually { picker.renderedPeek?.pdf != nil }
        let preview = try XCTUnwrap(picker.renderedPeek?.pdf)
        XCTAssertEqual(URL(string: preview.uri)?.standardizedFileURL, pdf.standardizedFileURL)
        XCTAssertNotNil(preview.attachment)
        XCTAssertEqual(preview.pageLabels, ["i", "1", "2"])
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
    }
}
