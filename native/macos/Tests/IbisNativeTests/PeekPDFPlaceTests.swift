import AppKit
import Foundation
import SwiftUI
import XCTest
@testable import IbisNative

/// The PDF preview opens where the person was, or on the search's first match,
/// and numbers printed pages from one the person typed. Invented data only.
final class PeekPDFPlaceTests: XCTestCase {
    @MainActor
    func testReopensOnTheLastPageAndNumbersPagesFromATypedOne() async throws {
        let fixture = try Fixture()
        let picker = try await peekedPicker(fixture, query: "Invented Atlas")
        let first = try XCTUnwrap(picker.renderedPeek?.pdf)
        XCTAssertNil(first.pageLabels)
        let place = try XCTUnwrap(first.place, "Recent citations is on, so the engine keeps a place")
        XCTAssertNil(place.page)
        XCTAssertNil(place.offset)

        let reader = try XCTUnwrap(PeekPDFReader(row: XCTUnwrap(picker.peekRow), source: first, store: picker))
        let window = show(reader)
        defer { window.orderOut(nil) }
        try await eventually { reader.pageViewReady }
        XCTAssertEqual(reader.pageIndex, 0, "the query is not in the PDF, so it opens on the first page")
        XCTAssertEqual(reader.locator, "")
        reader.step(2)
        XCTAssertEqual(reader.pageIndex, 2)
        reader.setLocator("217")
        reader.step(1)
        XCTAssertEqual(reader.pageIndex, 3)
        // The engine learns 217 − 3 and numbers the next page.
        try await eventually(observed: reader.locator) { reader.locator == "218" }
        reader.step(-3)
        XCTAssertEqual(reader.locator, "215")
        reader.step(1)
        reader.setLocator("xii")
        reader.step(1)
        try await eventually(observed: reader.locator) { reader.locator == "217" }
        XCTAssertEqual(reader.pageIndex, 2)
        reader.close()

        // A new opening, as after quitting: the place comes from the engine's file.
        picker.togglePeek()
        try await eventually { picker.renderedPeek == nil }
        picker.togglePeek()
        try await eventually(observed: String(describing: picker.renderedPeek?.pdf?.place)) {
            picker.renderedPeek?.pdf?.place?.page == 3
        }
        let again = try XCTUnwrap(picker.renderedPeek?.pdf)
        XCTAssertEqual(again.place?.offset, 214)
        let reopened = try XCTUnwrap(PeekPDFReader(row: XCTUnwrap(picker.peekRow), source: again, store: picker))
        XCTAssertEqual(reopened.pageIndex, 2)
        XCTAssertEqual(reopened.locator, "217")
        let second = show(reopened)
        defer { second.orderOut(nil) }
        try await eventually { reopened.pageViewReady }
        XCTAssertEqual(reopened.pageIndex, 2)
        reopened.step(-2)
        XCTAssertEqual(reopened.locator, "215")
        reopened.close()
    }

    @MainActor
    func testOpensOnTheFirstMatchAfterTheFirstPageUnlessAPageIsRemembered() async throws {
        let fixture = try Fixture()
        let picker = try await peekedPicker(fixture, query: "Lanterns")
        let source = try XCTUnwrap(picker.renderedPeek?.pdf)
        XCTAssertNil(source.place?.page)
        let reader = try XCTUnwrap(PeekPDFReader(row: XCTUnwrap(picker.peekRow), source: source, store: picker))
        XCTAssertEqual(reader.pageIndex, 0)
        let window = show(reader)
        defer { window.orderOut(nil) }
        // Page 1 also says "lanterns", where title words land; the later match wins.
        try await eventually(observed: "page \(reader.pageIndex), \(reader.matches.count) matches") {
            reader.pageIndex == 2 && reader.matchIndex == 0
        }
        let highlighted = try XCTUnwrap(reader.pageView?.highlightedSelections?.first)
        XCTAssertEqual(highlighted.string?.lowercased(), "lanterns")
        XCTAssertEqual(highlighted.pages.first.map(reader.document.index(for:)), 2)
        XCTAssertEqual(reader.matches.count, 1)
        XCTAssertFalse(reader.findOpen, "the match shows without taking the keyboard from the picker")
        XCTAssertNil(picker.details(for: reader.row.id).locator, "opening does not choose a page to cite")
        // Find starts afresh rather than searching the picker's words again.
        reader.openFind()
        XCTAssertEqual(reader.findQuery, "")
        XCTAssertTrue(reader.matches.isEmpty)
        reader.closeFind()
        reader.step(1)
        reader.close()

        // The page last read wins over the match: no search runs.
        let remembered = try await reopened(picker, page: 4)
        let second = try XCTUnwrap(PeekPDFReader(row: XCTUnwrap(picker.peekRow), source: remembered, store: picker))
        XCTAssertEqual(second.pageIndex, 3)
        let window2 = show(second)
        defer { window2.orderOut(nil) }
        try await eventually { second.pageViewReady }
        XCTAssertFalse(second.openingFind)
        try await Task.sleep(for: .milliseconds(500))
        XCTAssertEqual(second.pageIndex, 3)
        XCTAssertTrue(second.matches.isEmpty)
        XCTAssertNil(second.pageView?.highlightedSelections?.first)
        second.close()
    }

    @MainActor
    private func reopened(_ picker: PickerStore, page: UInt64) async throws -> PickerPeekPdf {
        picker.togglePeek()
        try await eventually { picker.renderedPeek == nil }
        picker.togglePeek()
        try await eventually(observed: String(describing: picker.renderedPeek?.pdf?.place)) {
            picker.renderedPeek?.pdf?.place?.page == page
        }
        return try XCTUnwrap(picker.renderedPeek?.pdf)
    }

    @MainActor
    private func peekedPicker(_ fixture: Fixture, query: String) async throws -> PickerStore {
        try invented(pages: [
            "Invented preface on lanterns.",
            "Invented chapter opening.",
            "Invented page about lanterns at dusk.",
            "Invented closing remarks.",
        ]).write(to: fixture.root.appendingPathComponent("atlas.pdf"))
        let library = fixture.root.appendingPathComponent("Atlas.bib")
        try """
        @book{atlas2026,
          title={An Invented Atlas of Lanterns}, author={Lee, Ada}, year={2026},
          file={Invented atlas:atlas.pdf:application/pdf}
        }
        """.write(to: library, atomically: true, encoding: .utf8)
        try fixture.identifyDaemon()
        let picker = PickerStore(engine: fixture.client(), file: library, writeCitation: { _ in 0 })
        picker.present(app: nil)
        try await eventually { picker.libraryReady }
        picker.type(query)
        try await eventually { picker.settled && picker.librarySelection?.source.title == "An Invented Atlas of Lanterns" }
        picker.togglePeek()
        try await eventually { picker.renderedPeek?.pdf != nil }
        return picker
    }

    @MainActor
    private func show(_ reader: PeekPDFReader) -> NSWindow {
        let host = NSHostingView(rootView: PeekPDFReaderView(reader: reader, scale: PickerScale(.default), width: 480, height: 640))
        let window = NSWindow(contentRect: NSRect(x: -10000, y: -10000, width: 480, height: 640),
                              styleMask: .borderless, backing: .buffered, defer: false)
        window.contentView = host
        window.orderBack(nil)
        return window
    }
}

/// One line of text on each page, with no page labels.
private func invented(pages: [String]) -> Data {
    let kids = pages.indices.map { "\(4 + 2 * $0) 0 R" }.joined(separator: " ")
    var objects = [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Count \(pages.count) /Kids [\(kids)] /MediaBox [0 0 612 792] >>",
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ]
    for text in pages {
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
