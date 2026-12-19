import AppKit
import Foundation
import PDFKit
import SwiftUI
import XCTest
@testable import IbisNative

/// The PDF preview opens where the person was, or on the search's first match,
/// numbers printed pages from one the person typed, scrolls as one column, quotes
/// across a page break and opens Zotero's own PDFs there. Invented data only.
final class PeekPDFPlaceTests: XCTestCase {
    @MainActor
    private func openAtPage(_ number: Int, in picker: PickerStore) async throws {
        XCTAssertTrue(picker.run(.actions))
        try await eventually { picker.settled && picker.inPalette }
        picker.type("Open at Page \(number)")
        try await eventually { picker.settled && picker.state?.palette?.action == .openAtPage }
        picker.deliver(runAction: true)
        try await eventually { picker.settled && !picker.inPalette }
    }

    @MainActor
    func testOpenAtPageFromCommandsAfterTabUsesTheChosenReference() async throws {
        let fixture = try Fixture()
        let picker = try await peekedPicker(fixture, query: "Lanterns")
        let item = try XCTUnwrap(picker.highlight)
        picker.togglePeek()
        picker.add()
        try await eventually { picker.settled && picker.isAdded(item) && picker.query.isEmpty }
        XCTAssertFalse(picker.rows.contains { $0.id == item })
        try await openAtPage(2, in: picker)
        XCTAssertEqual(picker.peekRow?.id, item)
        try await eventually { picker.renderedPeek?.pdf != nil }
        let reader = try XCTUnwrap(PeekPDFReader(row: XCTUnwrap(picker.peekRow), source: XCTUnwrap(picker.renderedPeek?.pdf),
                                                 store: picker))
        picker.navigatePeek(in: reader)
        XCTAssertEqual(reader.pageIndex, 1)
        XCTAssertNil(picker.details(for: item).locator)
    }

    @MainActor
    func testOpenAtPageOpensTheRequestedPDFExternallyWhenPeekReadsAnother() async throws {
        let fixture = try Fixture()
        let outside = fixture.root.appendingPathComponent("outside.pdf")
        try inventedPDF(pages: ["First", "Second"]).write(to: outside)
        let picker = try await peekedPicker(fixture, query: "Lanterns", firstPDF: outside)
        XCTAssertTrue(picker.renderedPeek?.pdf?.uri.hasSuffix("/atlas.pdf") == true)
        picker.togglePeek()
        var opened: [URL] = []
        picker.openExternal = { opened.append($0); return true }
        try await openAtPage(2, in: picker)
        try await eventually { !opened.isEmpty || picker.renderedPeek != nil }
        XCTAssertEqual(opened, [outside.resolvingSymlinksInPath()])
        XCTAssertNil(picker.renderedPeek)
        XCTAssertNil(picker.peek)
    }

    @MainActor
    func testOpenAtPageReportsUnavailablePageAndSuppressesOpeningFind() async throws {
        let fixture = try Fixture()
        let picker = try await peekedPicker(fixture, query: "Lanterns")
        picker.togglePeek()
        try await openAtPage(42, in: picker)
        try await eventually { picker.renderedPeek?.pdf != nil }
        let reader = try XCTUnwrap(PeekPDFReader(row: XCTUnwrap(picker.peekRow), source: XCTUnwrap(picker.renderedPeek?.pdf),
                                                 store: picker))
        XCTAssertEqual(reader.openingQuery, "Lanterns")
        picker.navigatePeek(in: reader)
        XCTAssertEqual(picker.clientProblem, PickerWords.text(.readerPageUnavailable, "42"))
        XCTAssertTrue(reader.openingQuery.isEmpty)
        try await openAtPage(2, in: picker)
        try await eventually { picker.renderedPeek?.pdf != nil }
        picker.navigatePeek(in: reader)
        XCTAssertEqual(reader.pageIndex, 1)
        XCTAssertNil(picker.clientProblem)
    }

    @MainActor
    func testOpenAtPageOverridesSavedAndLivePositionsOnlyOnce() async throws {
        for labeled in [false, true] {
            let fixture = try Fixture()
            let picker = try await peekedPicker(fixture, query: "Lanterns", labeled: labeled)
            let item = try XCTUnwrap(picker.peekRow?.id)
            let place = try XCTUnwrap(picker.renderedPeek?.pdf?.place)
            let saved = await picker.rememberPdfPlace(.init(key: place.key, page: 4, printed: nil))
            XCTAssertEqual(saved?.page, 4)
            picker.usePeekPage(item, printedPage: "2")
            try await eventually { picker.settled && picker.details(for: item).locator?.value == "2" }
            picker.togglePeek()
            XCTAssertNil(picker.peek)

            let panel = PeekPanel()
            defer { panel.hide() }
            func draw() {
                panel.show(picker.peekRow, rendered: picker.renderedPeek, beside: .zero, textSize: .default,
                           visibleFrame: { _ in CGRect(x: -10000, y: -10000, width: 1200, height: 800) }, store: picker)
            }
            picker.send(.rowAction(action: .openAtPage, item: item))
            try await eventually { picker.settled && picker.renderedPeek?.pdf != nil }
            XCTAssertEqual(picker.renderedPeek?.pdf?.place?.page, 4)
            draw()
            let reader = try XCTUnwrap(panel.reader)
            try await eventually { reader.pageViewReady }
            let index = labeled ? 2 : 1 // The cover is numbered i when labels are present.
            XCTAssertEqual(reader.pageIndex, index)
            XCTAssertFalse(reader.openingFind)
            if labeled { XCTAssertEqual(reader.printedPage, "2") }

            picker.usePeekPage(item, printedPage: "1")
            try await eventually { picker.settled && picker.details(for: item).locator?.value == "1" }
            picker.send(.rowAction(action: .openAtPage, item: item))
            try await eventually { picker.settled }
            draw()
            XCTAssertTrue(panel.reader === reader)
            XCTAssertEqual(reader.pageIndex, index - 1)
            XCTAssertEqual(reader.pageView?.currentPage, reader.document.page(at: index - 1))
            if labeled { XCTAssertEqual(reader.printedPage, "1") }
            reader.step(1)
            draw()
            XCTAssertEqual(reader.pageIndex, index, "redrawing Peek must not replay the jump")
        }
    }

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
    func testASelectionRunningOnToTheNextPageQuotesThePageRange() async throws {
        let fixture = try Fixture()
        let picker = try await peekedPicker(fixture, query: "Invented Atlas")
        let source = try XCTUnwrap(picker.renderedPeek?.pdf)
        XCTAssertNotNil(source.attachment, "the engine reads the invented PDF's text")
        let reader = try XCTUnwrap(PeekPDFReader(row: XCTUnwrap(picker.peekRow), source: source, store: picker))
        let window = show(reader)
        defer { window.orderOut(nil) }
        try await eventually { reader.pageViewReady }
        let pageView = try XCTUnwrap(reader.pageView)
        // From "dusk." at the end of PDF page 3 to "Invented closing" on page 4.
        let third = try XCTUnwrap(reader.document.page(at: 2)), fourth = try XCTUnwrap(reader.document.page(at: 3))
        let thirdText = try XCTUnwrap(third.string) as NSString, fourthText = try XCTUnwrap(fourth.string) as NSString
        let start = thirdText.range(of: "dusk.").location, end = NSMaxRange(fourthText.range(of: "Invented closing"))
        let across = try XCTUnwrap(reader.document.selection(from: third, atCharacterIndex: start,
                                                             to: fourth, atCharacterIndex: end - 1))
        pageView.setCurrentSelection(across, animate: false)
        try await eventually(observed: String(describing: reader.selection)) { reader.selection?.runsOn == true }
        XCTAssertEqual(reader.selection?.page, 2)
        XCTAssertFalse(reader.canQuote, "page 3 has no printed number yet")

        // A number that teaches no offset leaves page 4 unnumbered: the first page is cited alone.
        reader.step(2)
        reader.setLocator("xii")
        let alone = try XCTUnwrap(reader.quotation)
        XCTAssertEqual(alone.printed, "xii")
        XCTAssertNil(alone.nextPrinted)
        var quoted = try await reader.quoted(alone)
        XCTAssertEqual(quoted.text, "“dusk. Invented closing” (Lee, 2026, p. xii)")

        // Once the engine numbers page 4 from a typed 217, the citation names both pages.
        reader.setLocator("217")
        try await eventually(observed: String(describing: reader.quotation)) { reader.quotation?.nextPrinted == "218" }
        let range = try XCTUnwrap(reader.quotation)
        XCTAssertEqual(range.printed, "217")
        quoted = try await reader.quoted(range)
        XCTAssertEqual(quoted.text, "“dusk. Invented closing” (Lee, 2026, pp. 217–218)")
        // Scrolling on keeps the selection and what it cites.
        reader.step(1)
        XCTAssertEqual(reader.quotation, range)
        reader.close()
    }

    @MainActor
    func testOpenInZoteroShowsOnlyForAZoteroAttachment() async throws {
        let fixture = try Fixture()
        let picker = try await peekedPicker(fixture, query: "Invented Atlas")
        let source = try XCTUnwrap(picker.renderedPeek?.pdf)
        XCTAssertNil(source.zoteroAttachment, "a .bib library's PDF is not Zotero's")
        let row = try XCTUnwrap(picker.peekRow)
        let reader = try XCTUnwrap(PeekPDFReader(row: row, source: source, store: picker))
        XCTAssertFalse(reader.inZotero, "the reader shows no Open in Zotero control")

        // The engine names Zotero's attachment key only for a PDF Zotero keeps.
        let kept = PickerPeekPdf(attachment: source.attachment, pageLabels: source.pageLabels, place: source.place,
                                 quoteStyle: source.quoteStyle, uri: source.uri, zoteroAttachment: "INVENTD1")
        reader.updateSource(kept)
        XCTAssertTrue(reader.inZotero)
        reader.updateSource(source)
        XCTAssertFalse(reader.inZotero)
        reader.close()

        // The engine reads the control's request and refuses it only because this reference is not Zotero's.
        do {
            _ = try await picker.libraryReader().zoteroLink(item: row.id, attachment: "INVENTD1", pdfPage: 2)
            XCTFail("a .bib reference has no Zotero link")
        } catch {
            XCTAssertTrue(String(describing: error).contains("zotero-reference-needed"), "\(error)")
        }
    }

    @MainActor
    func testScrollingThePagesTracksThePageAndZoomKeepsIt() async throws {
        let fixture = try Fixture()
        let picker = try await peekedPicker(fixture, query: "Invented Atlas")
        let reader = try XCTUnwrap(PeekPDFReader(row: XCTUnwrap(picker.peekRow), source: XCTUnwrap(picker.renderedPeek?.pdf),
                                                 store: picker))
        let window = show(reader)
        defer { window.orderOut(nil) }
        try await eventually { reader.pageViewReady }
        let pageView = try XCTUnwrap(reader.pageView)
        XCTAssertEqual(pageView.displayMode, .singlePageContinuous)
        XCTAssertTrue(pageView.autoScales, "pages open at the view's width")
        reader.step(1)
        reader.setLocator("215")

        // Scrolling the column, as a trackpad does, makes the page scrolled to current.
        try scroll(pageView, to: 2)
        try await eventually(observed: "page \(reader.pageIndex)") { reader.pageIndex == 2 }
        // The engine learned 215 − 2 and numbers the page scrolled to.
        try await eventually(observed: reader.locator) { reader.locator == "216" }
        // A small scroll keeps the page.
        try scroll(pageView, to: 2, by: 12)
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertEqual(reader.pageIndex, 2)

        // Zooming keeps the page; Actual Size and Zoom to Fit behave as in Preview.
        reader.zoom(.larger)
        XCTAssertFalse(pageView.autoScales)
        reader.zoom(.actualSize)
        XCTAssertEqual(pageView.scaleFactor, 1, accuracy: 0.001)
        reader.zoom(.fitWidth)
        XCTAssertTrue(pageView.autoScales)
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertEqual(reader.pageIndex, 2)

        // The last page is current once gone to, though it cannot scroll to the top.
        reader.step(1)
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertEqual(reader.pageIndex, 3)
        XCTAssertEqual(reader.locator, "217")
        reader.close()
    }

    @MainActor
    func testWidePagesFollowThePageGoneToAsAThumbnailDoes() async throws {
        let fixture = try Fixture()
        let picker = try await peekedPicker(fixture, query: "Invented Atlas", wide: true)
        let reader = try XCTUnwrap(PeekPDFReader(row: XCTUnwrap(picker.peekRow), source: XCTUnwrap(picker.renderedPeek?.pdf),
                                                 store: picker))
        let window = show(reader)
        defer { window.orderOut(nil) }
        try await eventually { reader.pageViewReady }
        let pageView = try XCTUnwrap(reader.pageView)
        XCTAssertGreaterThan(pageView.visiblePages.count, 1, "slides at the view's width show more than one page")
        // A thumbnail click goes through PDFKit and reaches the reader as a page change.
        for index in [1, 3, 2] {
            pageView.go(to: try XCTUnwrap(reader.document.page(at: index)))
            try await eventually(observed: "page \(reader.pageIndex), wanted \(index)") { reader.pageIndex == index }
        }
        reader.step(-1)
        XCTAssertEqual(reader.pageIndex, 1)
        // Scrolled with several slides in view, the reader names the page PDFKit and its thumbnails mark.
        try scroll(pageView, to: 0, by: 6)
        try await Task.sleep(for: .milliseconds(300))
        let marked = try XCTUnwrap(pageView.currentPage)
        XCTAssertEqual(reader.pageIndex, reader.document.index(for: marked))
        reader.close()
    }

    /// Scrolls the pages as the person does, with the live scroll PDFKit follows.
    @MainActor
    private func scroll(_ pageView: PDFView, to index: Int, by points: CGFloat = 0) throws {
        let clip = try XCTUnwrap(pageView.documentView?.enclosingScrollView?.contentView)
        let scrollView = try XCTUnwrap(clip.enclosingScrollView)
        let page = try XCTUnwrap(pageView.document?.page(at: index))
        let top = pageView.convert(pageView.convert(page.bounds(for: pageView.displayBox), from: page), to: pageView.documentView)
        NotificationCenter.default.post(name: NSScrollView.willStartLiveScrollNotification, object: scrollView)
        clip.scroll(to: NSPoint(x: clip.bounds.minX, y: top.minY + points))
        scrollView.reflectScrolledClipView(clip)
        NotificationCenter.default.post(name: NSScrollView.didLiveScrollNotification, object: scrollView)
        NotificationCenter.default.post(name: NSScrollView.didEndLiveScrollNotification, object: scrollView)
    }

    @MainActor
    private func reopened(_ picker: PickerStore, page: UInt64) async throws -> PickerPeekPdf {
        // The closing reader writes its place as Peek closes; a reopening that reads first opens again.
        let deadline = ContinuousClock.now + .seconds(10)
        while true {
            picker.togglePeek()
            try await eventually { picker.renderedPeek == nil }
            picker.togglePeek()
            try await eventually { picker.renderedPeek?.pdf?.place != nil }
            if picker.renderedPeek?.pdf?.place?.page == page { break }
            guard ContinuousClock.now < deadline else {
                XCTFail("Peek reopened at \(String(describing: picker.renderedPeek?.pdf?.place)), not page \(page)")
                throw CancellationError()
            }
            try await Task.sleep(for: .milliseconds(100))
        }
        return try XCTUnwrap(picker.renderedPeek?.pdf)
    }

    @MainActor
    private func peekedPicker(_ fixture: Fixture, query: String, wide: Bool = false, labeled: Bool = false,
                              firstPDF: URL? = nil) async throws -> PickerStore {
        let folder = fixture.root.appendingPathComponent("Library")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try inventedPDF(wide: wide, labeled: labeled, pages: [
            "Invented preface on lanterns.",
            "Invented chapter opening.",
            "Invented page about lanterns at dusk.",
            "Invented closing remarks.",
        ]).write(to: folder.appendingPathComponent("atlas.pdf"))
        let library = folder.appendingPathComponent("Atlas.bib")
        let first = firstPDF.map { ":\($0.path):PDF;" } ?? ""
        try """
        @book{atlas2026,
          title={An Invented Atlas of Lanterns}, author={Lee, Ada}, year={2026},
          file={\(first)Invented atlas:atlas.pdf:application/pdf}
        }
        """.write(to: library, atomically: true, encoding: .utf8)
        try fixture.identifyDaemon()
        let picker = PickerStore(engine: fixture.client(), file: library, writeCitation: { _ in 0 }, legacyPeekPDF: true)
        picker.openExternal = { _ in XCTFail("Unexpected external open"); return false }
        picker.present(app: nil)
        try await eventually { picker.libraryReady }
        picker.type(query)
        try await eventually { picker.settled && picker.rows.first(where: { $0.id == picker.highlight })?.title == "An Invented Atlas of Lanterns" }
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
