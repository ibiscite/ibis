import AppKit
import XCTest
@testable import IbisNative

private func dialog(_ query: String, _ turn: UInt64) -> PreviewWireLinkDialog {
    .init(cancelLabel: "Cancel", chosen: 0, confirmEnabled: true, confirmLabel: "Link",
          countLabel: "1 result", createEnabled: true, createLabel: "Create", createSelected: false,
          doc: 7, empty: nil, notice: nil, query: query,
          rows: [.init(byline: "Reed", reason: nil, source: "Atlas", title: query)],
          searchLabel: "Search", title: "Link", turn: turn)
}

private func looseDocument() -> PreviewDocumentInfo {
    let anchor = PreviewWireAnchor(hit: nil, place: .init(page: 4, y: 700), quote: nil, revision: "spring")
    return PreviewDocumentInfo(.init(anchor: anchor, authors: nil, choose: nil, citeEnabled: true, doc: 9,
        first: nil, handleKey: "loose", identity: "atlas", linkLabel: "Link", pages: 8, passage: nil, peekOpenLabel: nil, reference: nil,
        title: "Atlas.pdf", year: nil, zotero: false), generation: 6)
}

@MainActor
final class PreviewSharedFiles: FileSharingPicker {
    var files: [URL] = []

    override func show(_ items: [Any], relativeTo rect: CGRect, of view: NSView, onFailure: (() -> Void)?) {
        files += items.compactMap { $0 as? URL }
    }
}

final class PreviewReaderTests: XCTestCase {
    func testIncompleteSearchNeverClaimsNoMatchesOrAFinalCount() {
        for total in [0, 3] {
            let label = PreviewReader.matchCount(total: total, index: nil, searching: false, failed: true,
                                                 empty: false) { id, _ in id }
            XCTAssertTrue(label.contains("find-incomplete"))
            XCTAssertFalse(label.contains("no-matches"))
            XCTAssertEqual(label.contains("match-count"), total > 0)
        }
    }

    func testPreviewLooseFileKeepsExplicitLibrary() {
        let loose = PreviewOpenRequest(target: .file(path: "tides.pdf"), libraryFile: "references.bib")
        XCTAssertEqual(loose.withLibraryFallback("default.bib").libraryFile, "references.bib")
        let plain = PreviewOpenRequest(target: .file(path: "tides.pdf"))
        XCTAssertNil(plain.withLibraryFallback("default.bib").libraryFile)
        let key = PreviewOpenRequest(target: .key(key: "tides"))
        XCTAssertEqual(key.withLibraryFallback("default.bib").libraryFile, "default.bib")
    }

    @MainActor
    func testPreviewLinkSkipsObsoleteRowsAndCancelsAtLatestTurn() async {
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
    func testPreviewLinkReturnOnlyConfirmsVisibleRows() async {
        let rows = expectation(description: "Search replied")
        let linked = expectation(description: "Confirmed")
        var requests: [PreviewWireLinkRequest] = []
        let initial = dialog("t", 1)
        let state = PreviewLinkState(initial, request: { request in
            requests.append(request)
            if case .search(let query) = request.command { return .link(value: dialog(query, 2)) }
            return .linked(authors: nil, doc: 7, reference: .init(key: "tides", library: "atlas"), resume: false,
                           title: "Tides", year: nil, zotero: false)
        }, finish: { _ in linked.fulfill() })
        let observation = state.$dialog.sink { if $0.turn == 2 { rows.fulfill() } }
        let sheet = PreviewLinkSheet(state: state)
        let first = sheet.searchField(initial)
        let enter = #selector(NSResponder.insertNewline(_:))
        first.change("tides")
        XCTAssertTrue(first.command?(enter) == true)
        await fulfillment(of: [rows], timeout: 2)
        observation.cancel()
        XCTAssertEqual(requests.map(\.command), [.search(query: "tides")])
        XCTAssertTrue(first.command?(enter) == true)
        XCTAssertTrue(state.canConfirm)
        let current = sheet.searchField(state.dialog).makeCoordinator()
        let field = NSSearchField()
        let editor = NSTextView()
        editor.setMarkedText("文", selectedRange: NSRange(location: 1, length: 0),
                             replacementRange: NSRange(location: NSNotFound, length: 0))
        for key in [enter, #selector(NSResponder.cancelOperation(_:)), #selector(NSResponder.moveDown(_:)),
                    #selector(NSResponder.moveUp(_:))] {
            XCTAssertFalse(current.control(field, textView: editor, doCommandBy: key))
        }
        editor.unmarkText()
        XCTAssertTrue(current.control(field, textView: editor, doCommandBy: enter))
        await fulfillment(of: [linked], timeout: 2)
        XCTAssertEqual(requests.map(\.command), [.search(query: "tides"), .confirm])
        XCTAssertEqual(requests.map(\.turn), [1, 2])
    }

    @MainActor
    func testPreviewRestorationOnlyUpdatesTheOpenedHandle() {
        var document = looseDocument()
        let anchor = document.anchor
        let reference = ItemRef(key: "tides", library: "atlas")
        let reply = PreviewWireReply.linked(authors: nil, doc: 9, reference: reference, resume: false,
                                            title: "Tides", year: nil, zotero: false)
        document.applyLink(.empty, in: document.doc)
        document.applyLink(reply, in: .init(id: 9, generation: 5))
        document.applyLink(reply, in: .init(id: 8, generation: 6))
        XCTAssertNil(document.reference)
        XCTAssertEqual(document.handleKey, "loose")
        document.applyLink(reply, in: document.doc)
        XCTAssertEqual(document.reference, reference)
        XCTAssertEqual(document.handleKey, "loose")
        XCTAssertTrue(document.matches(looseDocument()))
        XCTAssertEqual(document.anchor, anchor)
    }

    @MainActor
    func testPreviewLinkRetryUpdatesOnlyReferenceMetadata() async throws {
        let dialog = PreviewWireLinkDialog(cancelLabel: "Cancel", chosen: nil, confirmEnabled: true,
            confirmLabel: "Create and Link", countLabel: "0 results", createEnabled: true,
            createLabel: "Create", createSelected: true, doc: 9, empty: "No matches", notice: nil,
            query: "", rows: [], searchLabel: "Find", title: "Link", turn: 3)
        var document = looseDocument()
        let anchor = document.anchor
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
            return .linked(authors: "B. Reed", doc: 9, reference: item, resume: false,
                           title: "Tides", year: "2026", zotero: false)
        }, finish: { reply in
            if let reply { document.applyLink(reply, in: document.doc) }
            linked.fulfill()
        })
        let observation = state.$error.sink { if $0 == "Invented refusal" { refused.fulfill() } }
        state.send(.confirm, visibleTurn: dialog.turn)
        await fulfillment(of: [refused], timeout: 2)
        observation.cancel()
        XCTAssertEqual(state.dialog, dialog)
        XCTAssertNil(document.reference)
        state.send(.confirm, visibleTurn: dialog.turn)
        await fulfillment(of: [linked], timeout: 2)
        XCTAssertEqual(document.doc, .init(id: 9, generation: 6))
        XCTAssertEqual(document.anchor, anchor)
        XCTAssertEqual(document.reference, item)
        XCTAssertNil(document.linkLabel)
        XCTAssertEqual(document.title, "Tides")
        XCTAssertTrue(document.citeEnabled)
    }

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
    func testScrollReportsTheNewCitationPageBeforeReturn() {
        var page = 1
        let canvas = PreviewCanvas(pageCount: 3, initialPage: .init(number: 1,
            size: CGSize(width: 500, height: 700), accessibilityLabel: "41"), zoom: .actualSize,
            title: "Tides", loadPage: { _ in throw CancellationError() },
            loadTile: { _ in throw CancellationError() }, loadText: { _ in [] },
            onPlace: { page = $0.page }, onSelectionStart: { _ in }, onSelection: { _, _ in })
        let scroll = canvas.makeScrollView()
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 550, height: 320),
                              styleMask: [], backing: .buffered, defer: true)
        window.contentView = scroll
        window.layoutIfNeeded()
        scroll.contentView.scroll(to: NSPoint(x: 0, y: 730))
        scroll.reflectScrolledClipView(scroll.contentView)
        XCTAssertEqual(page, 2)
    }

    @MainActor
    func testPeekDoesNotSendAnEmptyPageField() throws {
        let fixture = try Fixture()
        let reader = PreviewReader(client: PreviewClient(engine: fixture.client()),
            request: PreviewOpenRequest(target: .file(fixture.root.appendingPathComponent("Atlas.pdf"))))
        reader.setDocument(looseDocument(), compact: true)
        XCTAssertNil(reader.field)
    }

    @MainActor
    func testPageFieldConsumesHeldReturnEvenAfterThePromptClears() throws {
        let fixture = try Fixture()
        let reader = PreviewReader(client: PreviewClient(engine: fixture.client()),
            request: PreviewOpenRequest(target: .file(fixture.root.appendingPathComponent("Atlas.pdf"))))
        for (key, character) in [(UInt16(36), "\r"), (UInt16(76), "\u{3}")] {
            func press(repeating: Bool) throws -> NSEvent {
                try XCTUnwrap(NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [],
                    timestamp: 0, windowNumber: 0, context: nil, characters: character,
                    charactersIgnoringModifiers: character, isARepeat: repeating, keyCode: key))
            }
            reader.editingPages = true
            XCTAssertFalse(reader.handle(try press(repeating: false)))
            reader.dismissPages()
            XCTAssertTrue(reader.handle(try press(repeating: true)))
            reader.editingPages = false
            XCTAssertFalse(reader.handle(try press(repeating: true)))
        }
    }

    @MainActor
    private func tidalReader(_ fixture: Fixture) throws -> PreviewReader {
        guard ProcessInfo.processInfo.environment["IBIS_PDFIUM"] != nil else { throw XCTSkip("No PDFium here.") }
        let papers = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("../../../../fixtures/native-macos").standardizedFileURL
        for name in ["Tidal Notebook.bib", "tidal-notebook.pdf"] {
            try FileManager.default.copyItem(at: papers.appendingPathComponent(name),
                                             to: fixture.root.appendingPathComponent(name))
        }
        try fixture.identifyDaemon()
        return PreviewReader(client: PreviewClient(engine: fixture.client()),
            request: PreviewOpenRequest(target: .item(attachment: nil, item: .key(value: "tidal-notebook")),
                                        libraryFile: fixture.root.appendingPathComponent("Tidal Notebook.bib").path))
    }

    @MainActor
    func testPageAnswerCopiesTheSelectedWordsAndTheCorrectedCitationOnce() async throws {
        let fixture = try Fixture()
        let reader = try tidalReader(fixture)
        var copies: [String] = []
        reader.writeCopy = { text, _, _ in
            copies.append(text)
            return true
        }
        reader.open()
        defer { reader.close() }
        try await eventually(observed: reader.correction) { reader.canSubmit }
        let page = reader.current.page
        reader.setSelection(PreviewCanvasDrag(from: .init(page: page, point: CGPoint(x: 60, y: 60)),
                                              to: .init(page: page, point: CGPoint(x: 500, y: 700)), mode: .text))
        try await eventually(observed: reader.status) { reader.selection != nil }
        let words = try XCTUnwrap(reader.selection).text.trimmingCharacters(in: .whitespacesAndNewlines)
        XCTAssertFalse(words.isEmpty)
        reader.pages = ""
        reader.act(.copyWithCitation)
        try await eventually(observed: reader.status) { reader.pagesWanted > 0 }
        XCTAssertTrue(copies.isEmpty)
        reader.pages = "52"
        try await eventually(observed: reader.correction) { reader.citation?.contains("52") == true }
        reader.submitPages()
        reader.submitPages()
        try await eventually(observed: reader.status) { !copies.isEmpty }
        XCTAssertEqual(copies.count, 1)
        let copied = try XCTUnwrap(copies.first)
        XCTAssertTrue(copied.hasPrefix("“\(words)” "), copied)
        XCTAssertTrue(copied.contains("Lee") && copied.contains("52"), copied)

        // The gesture can change between Return and the asynchronous action.
        let previous = reader.pagesWanted
        reader.pages = ""
        reader.act(.copyWithCitation)
        try await eventually(observed: reader.status) { reader.pagesWanted > previous }
        reader.pages = "53"
        reader.submitPages()
        reader.setSelection(nil)
        try await eventually(observed: reader.correction) { reader.canSubmit && reader.selection == nil }
        XCTAssertEqual(copies.count, 1)
    }

    @MainActor
    func testTheReaderShowsOneRunningHeadAndTheCitationForTheEditedPage() async throws {
        let fixture = try Fixture()
        let reader = try tidalReader(fixture)
        reader.open()
        defer { reader.close() }
        try await eventually(observed: reader.correction) { reader.canSubmit && reader.outlineInferred }
        XCTAssertEqual(reader.outline.map(\.title), [
            "The Tidal Notebook", "Measuring the shoreline", "The edge of the harbour", "The last marker"
        ])
        XCTAssertEqual(reader.pages, "41")
        XCTAssertTrue(try XCTUnwrap(reader.citation).contains("41"))
        XCTAssertEqual(reader.pagesWanted, 0)
        XCTAssertEqual(reader.field?.filled, "41")
        reader.pages = "4"
        reader.pages = "41"
        XCTAssertNotEqual(reader.field?.filled, "41", "Retyping the suggested page confirms it")
        reader.pages = "42"
        XCTAssertFalse(reader.canSubmit)
        reader.pages = "xii"
        try await eventually(observed: reader.correction) { reader.citation?.contains("xii") == true }
        reader.pages = ""
        try await eventually(observed: reader.correction) { reader.canSubmit }
        XCTAssertFalse(try XCTUnwrap(reader.citation).contains("xii"))
        XCTAssertEqual(reader.pagesWanted, 0)
    }

    @MainActor
    func testTwoLanguagesNeedsAnotherPDFAndTheOriginalSelection() async throws {
        let fixture = try Fixture()
        let reader = try tidalReader(fixture)
        let window = NSWindow(contentRect: CGRect(x: 0, y: 0, width: 400, height: 400),
                              styleMask: [], backing: .buffered, defer: true)
        reader.window = window
        reader.open()
        defer { reader.close(); withExtendedLifetime(window) {} }
        try await eventually { reader.isReady && !reader.commands.joined().isEmpty }
        let original = try XCTUnwrap(reader.commands.joined().first { $0.action == .useOriginal })
        let compare = try XCTUnwrap(reader.commands.joined().first { $0.action == .compareTranslation })
        XCTAssertFalse(reader.allows(original))
        XCTAssertFalse(reader.allows(compare))
        let drag = PreviewCanvasDrag(from: .init(page: 1, point: CGPoint(x: 60, y: 60)),
                                     to: .init(page: 1, point: CGPoint(x: 500, y: 700)), mode: .text)
        reader.setSelection(drag)
        reader.run(original)
        try await eventually(observed: reader.status) { reader.status == reader.word("original-ready") }
        reader.run(compare)
        try await eventually(observed: reader.status) { reader.status == reader.word("different-pdf") }
        reader.setSelection(drag)
        reader.run(compare)
        try await eventually(observed: reader.status) { reader.status == reader.word("original-needed") }
    }

    @MainActor
    func testTwoLanguagesJumpsToEachReadersOwnSelection() async throws {
        let first = try Fixture(), second = try Fixture()
        let original = try tidalReader(first), translation = try tidalReader(second)
        // Keep the fixture's PDF offsets while changing the second passage.
        let pdf = second.root.appendingPathComponent("tidal-notebook.pdf")
        var bytes = try Data(contentsOf: pdf)
        let range = try XCTUnwrap(bytes.range(of: Data("The last marker".utf8)))
        let translated = Data("Le dernier amer".utf8)
        XCTAssertEqual(range.count, translated.count)
        bytes.replaceSubrange(range, with: translated)
        try bytes.write(to: pdf)

        func window(for reader: PreviewReader) -> NSWindow {
            let window = NSWindow(contentRect: CGRect(x: 0, y: 0, width: 540, height: 540),
                                  styleMask: [.titled], backing: .buffered, defer: false)
            reader.window = window
            reader.open()
            return window
        }
        let left = window(for: original), right = window(for: translation)
        defer {
            if let sheet = right.attachedSheet { right.endSheet(sheet, returnCode: .cancel) }
            original.close()
            translation.close()
            left.orderOut(nil)
            right.orderOut(nil)
            withExtendedLifetime((first, second)) {}
        }
        try await eventually { original.isReady && translation.isReady }
        func select(_ reader: PreviewReader, page: Int) {
            reader.setSelection(.init(from: .init(page: page, point: CGPoint(x: 60, y: 60)),
                                      to: .init(page: page, point: CGPoint(x: 500, y: 700)), mode: .text))
        }
        select(original, page: 2)
        original.act(.useOriginal)
        try await eventually(observed: original.status) { original.status == original.word("original-ready") }
        select(translation, page: 3)
        try await eventually { translation.selection?.text.contains("Le dernier amer") == true }
        original.move(to: PreviewPlace(page: 1))
        translation.move(to: PreviewPlace(page: 1))
        for choice in [NSApplication.ModalResponse.alertFirstButtonReturn, .alertSecondButtonReturn] {
            translation.act(.compareTranslation)
            try await eventually(observed: translation.status) { right.attachedSheet != nil }
            right.endSheet(try XCTUnwrap(right.attachedSheet), returnCode: choice)
            let target = choice == .alertFirstButtonReturn ? original : translation
            let page = choice == .alertFirstButtonReturn ? 2 : 3
            try await eventually(observed: translation.status) { target.current.page == page }
        }
    }

    /// Share pressed before the engine has read the passage sends the passage, never the whole PDF.
    @MainActor
    func testShareWaitsForThePassageJustSelected() async throws {
        let fixture = try Fixture()
        let reader = try tidalReader(fixture)
        let window = NSWindow(contentRect: CGRect(x: 0, y: 0, width: 400, height: 400), styleMask: [], backing: .buffered, defer: true)
        let shared = PreviewSharedFiles()
        reader.window = window
        reader.sharing = shared
        reader.open()
        defer { reader.close() }
        try await eventually { reader.isReady && !reader.commands.joined().isEmpty }
        let share = try XCTUnwrap(reader.commands.joined().first { $0.action == .share })
        let page = reader.current.page
        reader.setSelection(PreviewCanvasDrag(from: .init(page: page, point: CGPoint(x: 60, y: 60)),
                                              to: .init(page: page, point: CGPoint(x: 500, y: 700)), mode: .text))
        XCTAssertNil(reader.selection)
        reader.run(share)
        try await eventually(observed: reader.status) { !shared.files.isEmpty }
        XCTAssertEqual(shared.files.first?.pathExtension, "txt")
        // With nothing selected, Share is the PDF.
        reader.setSelection(nil)
        reader.run(share)
        try await eventually(observed: reader.status) { shared.files.count == 2 }
        XCTAssertEqual(shared.files.last?.pathExtension, "pdf")
        // Another passage selected right after the press is not what was meant to go out.
        let first = PreviewCanvasDrag(from: .init(page: page, point: CGPoint(x: 60, y: 60)),
                                      to: .init(page: page, point: CGPoint(x: 500, y: 700)), mode: .text)
        reader.setSelection(first)
        reader.run(share)
        reader.setSelection(PreviewCanvasDrag(from: first.from, to: .init(page: page, point: CGPoint(x: 300, y: 300)),
                                              mode: .text))
        try await eventually { reader.selection != nil }
        XCTAssertNil(reader.status)
        XCTAssertEqual(shared.files.count, 2)
        // A passage that could not be read never becomes the whole PDF, however late Share is pressed.
        reader.setSelection(PreviewCanvasDrag(from: .init(page: 9_999, point: .zero),
                                              to: .init(page: 9_999, point: CGPoint(x: 9, y: 9)), mode: .text))
        try await eventually { reader.status != nil }
        let refusal = reader.status
        reader.run(share)
        XCTAssertEqual(reader.status, refusal)
        XCTAssertEqual(shared.files.count, 2)
    }

    @MainActor
    func testSidebarFoldsInASmallWindowUnlessThePersonClosedIt() async throws {
        let fixture = try Fixture()
        let request = PreviewOpenRequest(target: .file(fixture.root.appendingPathComponent("Atlas.pdf")))
        let reader = PreviewReader(client: PreviewClient(engine: fixture.client()), request: request)
        let window = try XCTUnwrap(PreviewWindow(reader: reader) {}.window)
        func resize(_ width: CGFloat) async throws {
            window.setContentSize(NSSize(width: width, height: 600))
            window.layoutIfNeeded()
            try await Task.sleep(for: .milliseconds(100))
        }
        try await resize(1000)
        XCTAssertEqual(reader.columns, .all)
        try await resize(580)
        XCTAssertEqual(reader.columns, .detailOnly)
        try await resize(1000)
        XCTAssertEqual(reader.columns, .all)
        reader.columns = .detailOnly
        try await resize(580)
        try await resize(1000)
        XCTAssertEqual(reader.columns, .detailOnly)
    }

    @MainActor
    func testPreviewHandoffKeepsThePlace() throws {
        let fixture = try Fixture()
        let request = PreviewOpenRequest(target: .file(fixture.root.appendingPathComponent("Atlas.pdf")))
        let client = PreviewClient(engine: fixture.client())
        let reader = PreviewReader(client: client, request: request, connectedPicker: { true })
        func document(_ revision: String, page: UInt64, library: String = "one") -> PreviewDocumentInfo {
            let anchor = PreviewWireAnchor(hit: nil, place: .init(page: page, y: 2500), quote: nil, revision: revision)
            return PreviewDocumentInfo(.init(anchor: anchor, authors: nil, choose: nil, citeEnabled: true, doc: page, first: nil, handleKey: revision + library, identity: "atlas",
                linkLabel: "Link", pages: 10, passage: nil, peekOpenLabel: nil, reference: nil, title: "Atlas", year: nil,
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
        reader.applyOpen(expansion, find: "archipelago", reopening: true)
        XCTAssertEqual(reader.current, PreviewPlace(page: 7, y: 2500))
        XCTAssertEqual(reader.back, [first.openAt])
        XCTAssertEqual(reader.query, "archipelago")
        XCTAssertTrue(reader.showFind)
        reader.setSelection(PreviewCanvasDrag(from: .init(page: 1, point: .zero),
                                              to: .init(page: 1, point: CGPoint(x: 60, y: 60)), mode: .text))
        reader.pages = "31"
        expansion.asksPage = true
        reader.applyOpen(expansion, find: nil, reopening: true)
        XCTAssertTrue(reader.canCite)
        XCTAssertEqual(reader.pages, "")
    }

    @MainActor
    func testPreviewRequestKeepsOnlyTheFileInRecents() throws {
        let fixture = try Fixture()
        let request = PreviewOpenRequest(target: .file(fixture.root.appendingPathComponent("Atlas.pdf")),
            printed: "v", libraryFile: "atlas.bib", peek: 2,
            handoff: .init(hit: nil, place: .init(page: 7, y: 0), quote: nil, revision: "spring"))
        let recent = try XCTUnwrap(request.recent)
        XCTAssertEqual(recent.target, request.target)
        XCTAssertEqual(recent.libraryFile, request.libraryFile)
        XCTAssertNil(recent.handoff)
        XCTAssertNil(recent.printed)
        XCTAssertNil(recent.peek)
    }

    func testThePageFillsItsWindowUpToTheWidestThatReadsWell() {
        let page: CGFloat = 612, margin = CGFloat(LayoutTokens.readerPageMargin)
        for (viewport, width) in [(580, 548), (832, 800), (882, 850), (1500, 850)] as [(CGFloat, CGFloat)] {
            let shown = PreviewCanvasZoom.fit(viewport: viewport, page: page, margin: margin) * page
            XCTAssertEqual(shown, width, accuracy: 0.01)
            XCTAssertLessThanOrEqual(shown + 2 * margin, viewport + 0.01, "both margins stay in view")
        }
    }

    func testPreviewZoomOutNeverEnlargesAWidePage() {
        XCTAssertEqual(PreviewCanvasZoom.fitWidth.stepped(by: 0.8, fit: 0.1), .fitWidth)
        XCTAssertEqual(PreviewCanvasZoom.scale(4).stepped(by: 1.2, fit: 0.1), .scale(4))
    }
}
