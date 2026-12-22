import XCTest
@testable import IbisNative

final class PreviewReaderTests: XCTestCase {
    @MainActor
    func testPreviewHandoffKeepsThePlaceAndPendingCitation() throws {
        let fixture = try Fixture()
        let request = PreviewOpenRequest(target: .file(fixture.root.appendingPathComponent("Atlas.pdf")))
        let client = PreviewClient(engine: fixture.client())
        let reader = PreviewReader(client: client, request: request, connectedPicker: { true })
        func document(_ revision: String, page: UInt64) -> PreviewDocumentInfo {
            let anchor = PreviewWireAnchor(hit: nil, place: .init(page: page, y: 2500), quote: nil, revision: revision)
            return PreviewDocumentInfo(.init(anchor: anchor, authors: nil, doc: page, first: nil, identity: "atlas",
                pages: 10, peekOpenLabel: nil, reference: nil, requestedMissing: nil, title: "Atlas", year: nil,
                zotero: false), generation: 1)
        }
        let first = document("spring", page: 1)
        let next = document("spring", page: 7)
        XCTAssertTrue(first.matches(next))
        XCTAssertFalse(first.matches(document("summer", page: 7)))
        reader.setDocument(first, compact: false)
        XCTAssertFalse(reader.needsPickerDocument(next))
        let standalone = PreviewReader(client: client, request: request)
        standalone.setDocument(first, compact: false)
        XCTAssertTrue(standalone.needsPickerDocument(next))
        var expansion = request
        expansion.handoff = next.anchor
        expansion.pendingCitation = 7
        reader.applyOpen(expansion, find: "archipelago", reopening: true)
        XCTAssertEqual(reader.current, PreviewPlace(page: 7, y: 2500))
        XCTAssertEqual(reader.back, [first.openAt])
        XCTAssertEqual(reader.askedPage, 7)
        XCTAssertEqual(reader.query, "archipelago")
        XCTAssertTrue(reader.showFind)
        reader.cancelPage()
        XCTAssertNil(reader.askedPage)
    }
}
