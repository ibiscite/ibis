import XCTest
@testable import IbisNative

final class PreviewReaderTests: XCTestCase {
    @MainActor
    func testReaderWindowKeepsAReadableSize() throws {
        let fixture = try Fixture()
        func window(_ name: String) -> PreviewWindow {
            let request = PreviewOpenRequest(target: .file(fixture.root.appendingPathComponent(name)))
            return PreviewWindow(reader: PreviewReader(client: PreviewClient(engine: fixture.client()), request: request)) {}
        }
        let opened = try XCTUnwrap(window("Atlas.pdf").window)
        XCTAssertGreaterThanOrEqual(opened.frame.width, opened.contentMinSize.width)
        XCTAssertGreaterThanOrEqual(opened.frame.height, opened.contentMinSize.height)
        let size = opened.frame.size
        opened.keepSize(showing: try XCTUnwrap(window("Tides.pdf").window?.contentViewController))
        XCTAssertEqual(opened.frame.size, size)
    }

    @MainActor
    func testPreviewHandoffKeepsThePlaceAndPendingCitation() throws {
        let fixture = try Fixture()
        let request = PreviewOpenRequest(target: .file(fixture.root.appendingPathComponent("Atlas.pdf")))
        let client = PreviewClient(engine: fixture.client())
        let reader = PreviewReader(client: client, request: request, connectedPicker: { true })
        func document(_ revision: String, page: UInt64, library: String = "one") -> PreviewDocumentInfo {
            let anchor = PreviewWireAnchor(hit: nil, place: .init(page: page, y: 2500), quote: nil, revision: revision)
            return PreviewDocumentInfo(.init(anchor: anchor, authors: nil, doc: page, first: nil, handleKey: revision + library, identity: "atlas",
                pages: 10, peekOpenLabel: nil, reference: nil, requestedMissing: nil, title: "Atlas", year: nil,
                zotero: false), generation: 1)
        }
        let first = document("spring", page: 1)
        let next = document("spring", page: 7)
        XCTAssertTrue(first.matches(next))
        let refreshed = document("spring", page: 7, library: "two")
        XCTAssertTrue(first.matches(refreshed))
        reader.setDocument(first, compact: false)
        XCTAssertFalse(reader.needsDocument(next, fromPicker: true))
        XCTAssertTrue(reader.needsDocument(refreshed, fromPicker: true))
        XCTAssertTrue(reader.needsDocument(refreshed, fromPicker: false))
        XCTAssertTrue(reader.needsDocument(document("summer", page: 7), fromPicker: true))
        let standalone = PreviewReader(client: client, request: request)
        standalone.setDocument(first, compact: false)
        XCTAssertTrue(standalone.needsDocument(next, fromPicker: true))
        var expansion = request
        expansion.handoff = next.anchor
        expansion.pendingCitation = 7
        reader.applyOpen(expansion, find: "archipelago", reopening: true)
        XCTAssertEqual(reader.current, PreviewPlace(page: 7, y: 2500))
        XCTAssertEqual(reader.back, [first.openAt])
        XCTAssertEqual(reader.askedPage, 7)
        XCTAssertEqual(reader.query, "archipelago")
        XCTAssertTrue(reader.showFind)
        let confirmed = try XCTUnwrap(reader.takePage())
        reader.cancelPage()
        XCTAssertEqual(confirmed.action, .cite)
        XCTAssertEqual(confirmed.destination, 7)
        XCTAssertNil(reader.takePage())
        reader.applyOpen(expansion, find: nil, reopening: true)
        reader.cancelPage()
        XCTAssertNil(reader.takePage())
        reader.applyOpen(expansion, find: nil, reopening: true)
        expansion.pendingCitation = nil
        reader.applyOpen(expansion, find: nil, reopening: true)
        XCTAssertNil(reader.askedPage)
    }

    @MainActor
    func testPreviewRequestTransfersCitationOnceAndNeverToRecents() throws {
        let fixture = try Fixture()
        let request = PreviewOpenRequest(target: .file(fixture.root.appendingPathComponent("Atlas.pdf")),
            printed: "v", libraryFile: "atlas.bib", peek: 2,
            handoff: .init(hit: nil, place: .init(page: 7, y: 0), quote: nil, revision: "spring"), pendingCitation: 7)
        let recent = request.recent
        XCTAssertEqual(recent.target, request.target)
        XCTAssertEqual(recent.libraryFile, request.libraryFile)
        XCTAssertNil(recent.pendingCitation)
        XCTAssertNil(recent.handoff)
        XCTAssertNil(recent.printed)
        XCTAssertNil(recent.peek)
        let reader = PreviewReader(client: PreviewClient(engine: fixture.client()), request: request)
        XCTAssertEqual(reader.takeOpenRequest().pendingCitation, 7)
        XCTAssertNil(reader.takeOpenRequest().pendingCitation)
    }

    func testPreviewZoomOutNeverEnlargesAWidePage() {
        XCTAssertEqual(PreviewCanvasZoom.fitWidth.stepped(by: 0.8, fit: 0.1), .fitWidth)
        XCTAssertEqual(PreviewCanvasZoom.scale(4).stepped(by: 1.2, fit: 0.1), .scale(4))
    }
}
