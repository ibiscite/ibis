import XCTest
@testable import IbisNative

final class PreviewReaderTests: XCTestCase {
    @MainActor
    func testPreviewLinkSkipsObsoleteRowsAndCancelsAtLatestTurn() async {
        func dialog(_ query: String, _ turn: UInt64) -> PreviewWireLinkDialog {
            .init(cancelLabel: "Cancel", chosen: 0, confirmEnabled: true, confirmLabel: "Link",
                  countLabel: "1 result", createEnabled: true, createLabel: "Create", createSelected: false,
                  doc: 7, empty: nil, notice: nil, query: query,
                  rows: [.init(byline: "Reed", reason: nil, source: "Atlas", title: query)],
                  searchLabel: "Search", title: "Link", turn: turn)
        }
        let done = expectation(description: "Cancelled")
        var state: PreviewLinkState!
        state = PreviewLinkState(dialog("", 1), request: { request in
            XCTAssertEqual(request.doc, 7)
            switch request.turn {
            case 1:
                state.send(.search(query: "tides"))
                return .link(value: dialog("t", 2))
            case 2:
                XCTAssertEqual(state.dialog.query, "")
                XCTAssertEqual(request.command, .search(query: "tides"))
                state.cancel()
                return .link(value: dialog("tides", 3))
            default:
                XCTAssertEqual(request.turn, 3)
                XCTAssertEqual(request.command, .cancel)
                done.fulfill()
                return .empty
            }
        }, finish: { XCTAssertNil($0) })
        state.send(.search(query: "t"))
        await fulfillment(of: [done], timeout: 2)
        state = nil
    }

    @MainActor
    func testPreviewLinkRetryUpdatesOnlyReferenceMetadata() async throws {
        let dialog = PreviewWireLinkDialog(cancelLabel: "Cancel", chosen: nil, confirmEnabled: true,
            confirmLabel: "Create and Link", countLabel: "0 results", createEnabled: true,
            createLabel: "Create", createSelected: true, doc: 9, empty: "No matches", notice: nil,
            query: "", rows: [], searchLabel: "Find", title: "Link", turn: 3)
        let anchor = PreviewWireAnchor(hit: nil, place: .init(page: 4, y: 700), quote: nil, revision: "spring")
        var document = PreviewDocumentInfo(.init(anchor: anchor, authors: nil, citeEnabled: true, doc: 9,
            first: nil, identity: "atlas", linkLabel: "Link", pages: 8, peekOpenLabel: nil, reference: nil,
            requestedMissing: nil, title: "Atlas.pdf", year: nil, zotero: false), generation: 6)
        let item = ItemRef(key: "tides", library: "atlas")
        let linked = expectation(description: "Linked")
        let refused = expectation(description: "Refusal")
        var calls = 0
        let state = PreviewLinkState(dialog, request: { request in
            calls += 1
            XCTAssertEqual(request.command, .confirm)
            XCTAssertEqual(request.turn, 3)
            if calls == 1 {
                throw EngineClient.Rejected(code: -32602, data: .init(citationError: nil, code: .badInput,
                    reason: nil, text: "Invented refusal"))
            }
            return .linked(authors: "B. Reed", citeEnabled: true, doc: 9, reference: item,
                           title: "Tides", year: "2026", zotero: false)
        }, finish: { update in
            update?(&document)
            linked.fulfill()
        })
        let observation = state.$error.sink { if $0 == "Invented refusal" { refused.fulfill() } }
        state.send(.confirm)
        await fulfillment(of: [refused], timeout: 2)
        observation.cancel()
        XCTAssertEqual(state.dialog, dialog)
        XCTAssertNil(document.reference)
        state.send(.confirm)
        await fulfillment(of: [linked], timeout: 2)
        XCTAssertEqual(document.doc, .init(id: 9, generation: 6))
        XCTAssertEqual(document.anchor, anchor)
        XCTAssertEqual(document.reference, item)
        XCTAssertNil(document.linkLabel)
        XCTAssertEqual(document.title, "Tides")
        XCTAssertTrue(document.citeEnabled)
    }

    @MainActor
    func testPreviewHandoffKeepsThePlaceAndPendingCitation() throws {
        let fixture = try Fixture()
        let request = PreviewOpenRequest(target: .file(fixture.root.appendingPathComponent("Atlas.pdf")))
        let client = PreviewClient(engine: fixture.client())
        let reader = PreviewReader(client: client, request: request, connectedPicker: { true })
        func document(_ revision: String, page: UInt64) -> PreviewDocumentInfo {
            let anchor = PreviewWireAnchor(hit: nil, place: .init(page: page, y: 2500), quote: nil, revision: revision)
            return PreviewDocumentInfo(.init(anchor: anchor, authors: nil, citeEnabled: true, doc: page, first: nil, identity: "atlas",
                linkLabel: "Link", pages: 10, peekOpenLabel: nil, reference: nil, requestedMissing: nil, title: "Atlas", year: nil,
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
