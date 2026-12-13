import Foundation
import UniformTypeIdentifiers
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
        })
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
        let drag = picker.citationDrag()
        let textData: Data = try await withCheckedThrowingContinuation { continuation in
            drag.loadDataRepresentation(forTypeIdentifier: UTType.utf8PlainText.identifier) { data, error in
                if let data { continuation.resume(returning: data) }
                else { continuation.resume(throwing: error ?? CocoaError(.fileReadUnknown)) }
            }
        }
        let text = String(decoding: textData, as: UTF8.self)
        // A plain citation drags as plain text, as Enter pastes it (#2788).
        XCTAssertFalse(drag.hasItemConformingToTypeIdentifier(UTType.html.identifier))
        XCTAssertFalse(drag.hasItemConformingToTypeIdentifier(UTType.rtf.identifier))
        reader.cite()
        try await eventually { delivery != nil && !picker.isDelivering }
        XCTAssertEqual(delivery?.text, text)
        XCTAssertNil(delivery?.html)
        XCTAssertNil(delivery?.rtf)
    }
}
