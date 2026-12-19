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
        let drag = picker.citationDrag(revision: picker.state?.revision)
        let text = try await plainText(drag)
        // A plain citation drags as plain text, as Enter pastes it (#2788).
        XCTAssertFalse(drag.hasItemConformingToTypeIdentifier(UTType.html.identifier))
        XCTAssertFalse(drag.hasItemConformingToTypeIdentifier(UTType.rtf.identifier))
        reader.cite()
        try await eventually { delivery != nil && !picker.isDelivering }
        XCTAssertEqual(delivery?.text, text)
        XCTAssertNil(delivery?.html)
        XCTAssertNil(delivery?.rtf)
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
