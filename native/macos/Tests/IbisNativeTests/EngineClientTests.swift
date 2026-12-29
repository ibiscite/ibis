import AppKit
import CIbisNative
import Darwin
import Foundation
import XCTest
@testable import IbisNative

final class EngineClientTests: XCTestCase {
    @MainActor
    func testHeldWordWritePrecedesItsMatchingReceipt() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let ledger = fixture.settings.deletingLastPathComponent().appendingPathComponent("deliveries.json")
        let document = fixture.root.appendingPathComponent("invented-document")
        let client = fixture.client()
        let presentation = PickerPresentation(copy: nil, foregroundDocument: nil, hasPreviousZotero: nil, pasteReady: true, targetName: nil,
                                              wordPane: nil, zoteroPresence: nil)
        let opening = PickerOpenRequest(app: "com.microsoft.Word", appRun: nil, choose: nil, editor: nil, file: fixture.library.path,
                                        historyDocument: nil, identity: nil, language: .enUS, practice: nil, presentation: presentation,
                                        reload: nil, resume: nil, site: nil, summoned: nil, writerToken: nil)
        let result = try await client.openWhenRead(opening)
        let first = try await client.find("north", in: result.revision)
        try await client.press(try XCTUnwrap(first.formatButton), in: first)
        let menu = try await client.draw(in: result.revision, after: first.number) { $0.panel != nil }
        let apa = try XCTUnwrap(menu.buttons.first { $0.id.hasSuffix("apa") })
        try await client.press(apa.id, in: menu)
        let scene = try await client.draw(in: result.revision, after: menu.number) { $0.panel == nil && $0.main != nil }
        try await client.press(try XCTUnwrap(scene.main), in: scene)
        for await event in client.pickerChanges.stream {
            guard case let .task(news) = event else { continue }
            guard case let .deliver(delivery) = news.task else { return XCTFail("Expected a delivery") }
            XCTAssertNotNil(delivery.word)
            let before = try String(contentsOf: ledger, encoding: .utf8)
            XCTAssertTrue(before.contains(news.id) && before.contains("unknown"))
            XCTAssertTrue(FileManager.default.createFile(atPath: document.path, contents: Data("Vale".utf8)))
            let outcome = PickerOutcome.delivered(effect: .wordInserted, word: .written(edited: 0, stale: nil))
            try await client.pickerInput(PickerDoneMethod.self, .init(id: news.id, outcome: outcome))
            let recorded = try String(contentsOf: ledger, encoding: .utf8)
            XCTAssertTrue(recorded.contains(news.id) && recorded.contains("word-inserted"))
            return
        }
        XCTFail("No delivery")
    }

    @MainActor
    private func previewClient(_ fixture: Fixture) throws -> PreviewClient {
        PreviewClient(engine: try previewEngine(fixture))
    }

    @MainActor
    private func previewEngine(_ fixture: Fixture) throws -> EngineClient {
        let helper = fixture.root.appendingPathComponent("preview-engine")
        try #"""
        #!/bin/sh
        export LC_ALL=C
        cd "$(dirname "$0")" || exit 1
        send() {
          framed='{"channel":'"$channel"',"frame":'"$1"'}'
          printf 'Content-Length: %s\r\n\r\n%s' "${#framed}" "$framed"
        }
        while IFS= read -r header && IFS= read -r separator; do
          count=$(printf '%s' "$header" | tr -dc '0-9')
          request=$(dd bs=1 count="$count" 2>/dev/null | sed 's#\\/#/#g')
          case "$request" in *'"frame"'*) ;; *) continue ;; esac
          channel=$(printf '%s' "$request" | sed -n 's/^{"channel":\([0-9][0-9]*\).*/\1/p')
          id=$(printf '%s' "$request" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
          # Swift writes the fields in any order.
          case "$request" in
            *'"changes/subscribe"'*)
              result='{}'
              case "$request" in
                *'"desktop":true'*)
                  desktop=$channel
                  send '{"jsonrpc":"2.0","method":"ibis/changed","params":{"kind":"quote-offer","label":"Read the passage","offer":"invented"}}' ;;
                *) subscribed=$channel ;;
              esac ;;
            *'"kind":"quote"'*)
              [ -n "$desktop" ] && [ "$channel" = "$subscribed" ] || exit 8
              case "$request" in
                *'"library_file"'*|*'"printed"'*|*'"words"'*|*'"handoff"'*|*'"peek"'*) exit 9 ;;
                *'"offer":"invented"'*) ;;
                *) exit 10 ;;
              esac
              result='{"kind":"started","job":14}'
              send '{"jsonrpc":"2.0","method":"ibis/changed","params":{"kind":"preview","job":14,"reply":{"kind":"open","value":{"doc":4,"identity":"tides","handle_key":"quote","pages":9,"title":"Tides","menu":[{"action":"share","title":"Share","with":["none","text"]}],"anchor":{"place":{"page":8,"y":2500},"revision":"spring"}}}}}' ;;
            *'"preview/cancel"'*)
              case "$request" in
                *'"job":7'*) touch cancelled ;;
                *'"job":12'*) ;;
                *'"job":13'*)
                  send '{"jsonrpc":"2.0","method":"ibis/changed","params":{"kind":"preview","job":13,"reply":{"kind":"effect","relabeled":[],"value":{"kind":"added","next":"deliver"}}}}' ;;
                *) exit 2 ;;
              esac
              result='{"kind":"empty"}' ;;
            *atlas.pdf*)
              result='{"kind":"open","value":{"doc":1,"identity":"atlas","handle_key":"first","pages":9,"title":"Atlas","menu":[{"action":"share","title":"Share","with":["none","text"]}],"anchor":{"place":{"page":7,"y":0},"revision":"spring"}}}' ;;
            *'"query":"ebb"'*)
              result='{"kind":"hits","value":{"review":false,"done":true,"searched_pages":9,"hits":[{"place":{"page":7,"y":0},"rects":[{"top":1,"left":1,"right":20,"bottom":20}],"snippet":"ebb"}]}}' ;;
            *'"printed":"hold"'*)
              touch held
              while [ ! -e release ] && [ -d "$PWD" ]; do sleep 0.01; done
              result='{"kind":"go-to","value":{"kind":"page","page":7}}' ;;
            *'"preview/find"'*|*'"preview/go-to"'*)
              result='{"kind":"failure","message":"Invented page is offline","no_pdf":false,"title":"Atlas","retry":true}' ;;
            *'"preview/place"'*|*'"preview/close"'*)
              result='{"kind":"empty"}' ;;
            *'"preview/page"'*'"page":8'*|*'"page":8'*'"preview/page"'*)
              result='{"kind":"page","value":{"page":8,"width":612000,"height":792000,"rotation":0,"label":"xv","menu":[{"action":"share","title":"Share","with":["none","text"]}],"cite_label":"Cite","short":"xv","indicator":"Page xv of 9","description":"Page xv"}}' ;;
            *'"preview/page"'*)
              [ -e remembered ] || exit 5
              result='{"kind":"page","value":{"page":7,"width":612000,"height":792000,"rotation":0,"label":"xiv","menu":[{"action":"share","title":"Share","with":["none","text"]}],"cite_label":"Cite","short":"xiv","indicator":"Page xiv of 9","description":"Page xiv"}}' ;;
            *'"preview/highlights"'*)
              result='{"kind":"highlights","value":{"highlights":[]}}' ;;
            *'"preview/words"'*|*'"preview/outline"'*)
              result='{"kind":"empty"}' ;;
            *'"preview/keys"'*)
              result='{"kind":"keys","shortcuts":[{"id":"cite-page","key":{"key":"Return","modifiers":[]},"label":"Return","title":"Cite"},{"id":"open-preview","key":{"key":"Return","modifiers":["command"]},"label":"Command Return","title":"Open PDF"}]}' ;;
            *passages.pdf*)
              result='{"kind":"open","value":{"doc":3,"identity":"passages","handle_key":"passages","pages":9,"title":"Passages","menu":[{"action":"share","title":"Share","with":["none","text"]}],"anchor":{"place":{"page":7,"y":0},"revision":"spring"}}}' ;;
            *'"preview/select"'*)
              case "$request" in
                *'"mode":"word"'*) result='{"kind":"empty"}' ;;
                *'"mode":"line"'*) result='{"kind":"selection","value":{"id":40,"pages":"xiv","rects_by_page":[{"page":7,"rects":[]}],"text":"First tide"}}' ;;
                *)
                  result='{"kind":"selection","value":{"id":41,"pages":"xiv","rects_by_page":[],"text":"Next tide"}}'
                  if [ -e pending ]; then
                    send '{"jsonrpc":"2.0","method":"ibis/changed","params":{"kind":"preview","job":12,"reply":{"kind":"effect","relabeled":[],"value":{"kind":"file","name":"First.txt","path":"/invented/First.txt"}}}}'
                  fi ;;
              esac ;;
            *loose.pdf*)
              result='{"kind":"open","value":{"doc":2,"identity":"loose","handle_key":"loose","link_label":"Link","pages":9,"title":"loose.pdf","menu":[{"action":"share","title":"Share","with":["none","text"]}],"anchor":{"place":{"page":7,"y":0},"revision":"spring"}}}' ;;
            *'"preview/link"'*)
              result='{"kind":"linked","doc":2,"reference":{"library":"atlas","key":"tides"},"resume":true,"title":"Tides","menu":[{"action":"share","title":"Share","with":["none","text"]}]}' ;;
            *'"preview/act"'*'"doc":3'*|*'"doc":3'*'"preview/act"'*)
              # Report the request without opening a share sheet or writing the clipboard.
              action=$(printf '%s' "$request" | sed -n 's/.*"action":"\([^"]*\)".*/\1/p')
              selection=$(printf '%s' "$request" | sed -n 's/.*"selection":\([0-9]*\).*/\1/p')
              printf '%s\n' "$request" >> actions
              case "$action $selection" in
                'clear-selection ') touch cleared; result='{"kind":"empty"}' ;;
                'share 40') touch pending; result='{"kind":"started","job":12}' ;;
                'cite 40') touch staged; result='{"kind":"started","job":13}' ;;
                *)
                  if [ "$action" = share ] && [ -z "$selection" ]; then
                    [ -e cleared ] || touch widened
                    selection=PDF
                  fi
                  result='{"kind":"failure","message":"'"$action $selection"'","no_pdf":false,"title":"Passages","retry":false}' ;;
              esac ;;
            *'"preview/act"'*)
              case "$request" in *'"page":7'*) ;; *) exit 7 ;; esac
              case "$request" in
                *'"action":"resume"'*) result='{"kind":"effect","relabeled":[],"value":{"kind":"added","next":"deliver"}}' ;;
                *'"doc":2'*) result='{"kind":"link","value":{"cancel_label":"Cancel","confirm_enabled":true,"confirm_label":"Link","count_label":"","create_enabled":true,"create_label":"Create","create_selected":true,"doc":2,"empty":"","query":"","rows":[],"search_label":"Find","title":"Link","turn":1}}' ;;
                *'"text":"xiv"'*)
                  touch remembered
                  result='{"kind":"effect","relabeled":[{"page":7,"width":612000,"height":792000,"rotation":0,"label":"xiv","menu":[{"action":"share","title":"Share","with":["none","text"]}],"cite_label":"Cite","short":"xiv","indicator":"Page xiv of 9","description":"Page xiv"}],"value":{"kind":"added","next":"deliver"}}' ;;
                *'"text":"chap."'*) result='{"kind":"effect","relabeled":[],"value":{"kind":"page","problem":"Not a page number"}}' ;;
                *) exit 6 ;;
              esac ;;
            *cancel.pdf*)
              result='{"kind":"started","job":7}'
              touch started ;;
            *next.pdf*)
              [ -e cancelled ] || exit 3
              result='{"kind":"started","job":8}'
              send '{"jsonrpc":"2.0","method":"ibis/changed","params":{"kind":"preview","job":7,"reply":{"kind":"cancelled"}}}'
              send '{"jsonrpc":"2.0","method":"ibis/changed","params":{"kind":"preview","job":8,"reply":{"kind":"failure","message":"This PDF took too long to open","no_pdf":false,"title":"Invented Preview","retry":true}}}' ;;
            *malformed.pdf*)
              result='{"kind":"started","job":9}'
              send '{"jsonrpc":"2.0","method":"ibis/changed","params":{"kind":"preview","job":9,"reply":{"kind":"open","value":{}}}}' ;;
            *) exit 1 ;;
          esac
          send '{"jsonrpc":"2.0","id":'"$id"',"result":'"$result"'}'
        done
        """#.write(to: helper, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: helper.path)
        return fixture.client(binary: helper)
    }

    @MainActor
    func testLiveQuoteUsesTheSubscribedReaderOnTheSameDaemon() async throws {
        _ = NSApplication.shared
        let fixture = try Fixture()
        let engine = try previewEngine(fixture)
        let desktop = engine.separateConnection()
        let listener = EditorRequests(engine: desktop, open: { _ in XCTFail(); return false }, ended: { _ in })
        var offers = QuoteOffers()
        listener.start(quote: { offers.replace($0, label: $1) })
        defer { listener.stop() }
        try await eventually { offers.action != nil }
        let action = try XCTUnwrap(offers.action)
        XCTAssertEqual(action.label, "Read the passage")
        let request = try XCTUnwrap(offers.take(action.id)).withLibraryFallback("/invented/other.bib")
        XCTAssertNil(request.recent)
        let reader = PreviewReader(client: PreviewClient(engine: engine.separateConnection()), request: request)
        reader.open()
        defer { reader.close() }
        XCTAssertNil(reader.request)
        try await eventually(observed: reader.error) { reader.isReady }
        XCTAssertEqual(reader.current, PreviewPlace(page: 8, y: 2500))

        offers.replace("another", label: action.label)
        await desktop.closeDesktop()
        try await eventually { offers.action == nil }
    }

    @MainActor
    private func passageReader(_ fixture: Fixture, connected: @escaping () -> Bool = { false },
                               added: @escaping () -> Void = {}) async throws -> PreviewReader {
        _ = NSApplication.shared
        let reader = PreviewReader(client: try previewClient(fixture),
            request: PreviewOpenRequest(target: .file(fixture.root.appendingPathComponent("passages.pdf"))),
            connectedPicker: connected, citeAdded: { _ in added() })
        reader.open()
        try await eventually { reader.isReady && reader.openKey != nil }
        return reader
    }

    private func passage(_ mode: PreviewCanvasDrag.Mode = .text) -> PreviewCanvasDrag {
        .init(from: .init(page: 7, point: CGPoint(x: 10, y: 20)),
              to: .init(page: 7, point: CGPoint(x: 70, y: 20)), mode: mode)
    }

    @MainActor
    func testEmptyPassageRefusesShareUntilAnExplicitClear() async throws {
        let fixture = try Fixture()
        let reader = try await passageReader(fixture)
        let share = try XCTUnwrap(reader.commands.joined().first { $0.action == .share })
        reader.setSelection(passage(.word))
        try await eventually { reader.status != nil }
        let reason = try XCTUnwrap(reader.status)
        XCTAssertTrue(reason.contains("selected passage"))
        reader.act(.open)
        try await eventually { reader.status != reason }
        XCTAssertFalse(reader.allows(share))
        reader.act(.share)
        XCTAssertEqual(reader.status, reason)
        reader.setSelection(nil)
        reader.run(share)
        try await eventually(observed: reader.status) { reader.status == "share PDF" }
        XCTAssertTrue(FileManager.default.fileExists(atPath: fixture.root.appendingPathComponent("cleared").path))
        XCTAssertFalse(FileManager.default.fileExists(atPath: fixture.root.appendingPathComponent("widened").path))
    }

    @MainActor
    private func canvasWindow() -> NSWindow {
        NSWindow(contentRect: CGRect(x: 0, y: 0, width: 644, height: 280), styleMask: [], backing: .buffered, defer: false)
    }

    @MainActor
    private func canvas(_ reader: PreviewReader, in window: NSWindow,
                        selected: @escaping (PreviewCanvasDrag?) -> Void = { _ in }) throws -> PreviewDocumentView {
        let view = PreviewDocumentView()
        try XCTUnwrap(window.contentView).addSubview(view)
        reader.window = window
        reader.pagesView = view
        let page = PreviewCanvasPage(number: 7, size: CGSize(width: 612, height: 120), accessibilityLabel: "Seven")
        view.update(PreviewCanvas(pageCount: 8, initialPage: page, title: "Tides",
            loadPage: { _ in page }, loadTile: { _ in throw CancellationError() }, loadText: { _ in [] },
            onPlace: reader.remember, onSelectionStart: reader.beginSelection,
            onSelection: { drag, gesture in
                selected(drag)
                reader.setSelection(drag, gesture: gesture)
            }))
        return view
    }

    @MainActor
    private func mouse(_ type: NSEvent.EventType, in view: NSView, lower: Bool = false,
                       flags: NSEvent.ModifierFlags = []) throws -> NSEvent {
        let point = CGPoint(x: type == .leftMouseDown ? 60 : 160, y: view.bounds.maxY - (lower ? 70 : 210))
        return try XCTUnwrap(NSEvent.mouseEvent(with: type, location: view.convert(point, to: nil),
            modifierFlags: flags, timestamp: 0, windowNumber: view.window?.windowNumber ?? 0, context: nil,
            eventNumber: 1, clickCount: 1, pressure: 1))
    }

    @MainActor
    func testReturnAndShareWaitForMouseUp() async throws {
        let fixture = try Fixture()
        let reader = try await passageReader(fixture)
        let window = canvasWindow()
        let view = try canvas(reader, in: window)
        view.mouseDown(with: try mouse(.leftMouseDown, in: view))
        view.mouseDragged(with: try mouse(.leftMouseDragged, in: view))
        XCTAssertTrue(try reader.handle(keyEvent("\r", key: 36, flags: [], to: window)))
        view.mouseUp(with: try mouse(.leftMouseUp, in: view))
        try await eventually(observed: reader.status) { reader.status == "cite 41" }
        XCTAssertEqual(reader.pages, "xiv")
        view.mouseDown(with: try mouse(.leftMouseDown, in: view))
        view.mouseDragged(with: try mouse(.leftMouseDragged, in: view))
        reader.run(try XCTUnwrap(reader.commands.joined().first { $0.action == .share }))
        view.mouseUp(with: try mouse(.leftMouseUp, in: view))
        try await eventually(observed: reader.status) { reader.status == "share 41" }
        XCTAssertFalse(FileManager.default.fileExists(atPath: fixture.root.appendingPathComponent("widened").path))
    }

    @MainActor
    func testFreshSelectionOnLowerPageOwnsReturn() async throws {
        let fixture = try Fixture()
        let reader = try await passageReader(fixture)
        let window = canvasWindow()
        var drag: PreviewCanvasDrag?
        let view = try canvas(reader, in: window) { drag = $0 }
        view.mouseDown(with: try mouse(.leftMouseDown, in: view, lower: true))
        view.mouseDragged(with: try mouse(.leftMouseDragged, in: view, lower: true))
        view.mouseUp(with: try mouse(.leftMouseUp, in: view, lower: true))
        XCTAssertEqual(drag?.from.page, 8)
        XCTAssertEqual(reader.current.page, 7)
        XCTAssertTrue(try reader.handle(keyEvent("\r", key: 36, flags: [], to: window)))
        try await eventually(observed: reader.status) { reader.status == "cite 41" }
    }

    @MainActor
    func testRegionStopsAtTheEdgeOfItsFirstPage() async throws {
        let fixture = try Fixture()
        let reader = try await passageReader(fixture)
        let window = canvasWindow()
        var drag: PreviewCanvasDrag?
        let view = try canvas(reader, in: window) { drag = $0 }
        view.mouseDown(with: try mouse(.leftMouseDown, in: view, flags: .option))
        view.mouseDragged(with: try mouse(.leftMouseDragged, in: view, lower: true))
        view.mouseUp(with: try mouse(.leftMouseUp, in: view, lower: true))
        XCTAssertEqual(drag?.mode, .region)
        XCTAssertEqual(drag?.from.page, 7)
        XCTAssertEqual(drag?.to.page, 7)
        XCTAssertEqual(drag?.to.point.y, 120)
    }

    @MainActor
    func testInterruptedDragCannotShareAnIndependentSelection() async throws {
        let fixture = try Fixture()
        let reader = try await passageReader(fixture)
        let window = canvasWindow()
        let view = try canvas(reader, in: window)
        view.mouseDown(with: try mouse(.leftMouseDown, in: view))
        reader.act(.share)
        reader.setSelection(passage())
        view.mouseUp(with: try mouse(.leftMouseUp, in: view))
        reader.cite()
        try await eventually(observed: reader.status) { reader.status == "cite 41" }
        view.mouseDown(with: try mouse(.leftMouseDown, in: view))
        reader.act(.share)
        NotificationCenter.default.post(name: NSWindow.didResignKeyNotification, object: window)
        reader.act(.open)
        let cleared = fixture.root.appendingPathComponent("cleared")
        try await eventually { reader.status != "cite 41" && FileManager.default.fileExists(atPath: cleared.path) }
        view.mouseDown(with: try mouse(.leftMouseDown, in: view))
        reader.act(.share)
        view.removeFromSuperview()
        XCTAssertFalse(reader.allows(.init(action: .copy, title: "Copy", with: [.text])))
        reader.setSelection(passage())
        reader.cite()
        try await eventually(observed: reader.status) { reader.status == "cite 41" }
        let actions = try String(contentsOf: fixture.root.appendingPathComponent("actions"), encoding: .utf8)
        XCTAssertFalse(actions.contains(#""action":"share""#))
    }

    @MainActor
    func testReopenAndMatchEndThePreviousPassage() async throws {
        let fixture = try Fixture()
        let reader = try await passageReader(fixture)
        reader.setSelection(passage())
        try await eventually { reader.selection != nil }
        var incoming = try XCTUnwrap(reader.request)
        let place = PdfRenderPreviewPlace(page: 7, y: 0)
        let hit = PreviewWireHit(place: place, rects: [.init(bottom: 20, left: 1, right: 20, top: 1)],
                                 sentence: nil, snippet: "ebb")
        incoming.handoff = PreviewWireAnchor(hit: hit, place: place, quote: nil, revision: "spring")
        reader.applyOpen(incoming, find: nil, reopening: true)
        XCTAssertNil(reader.selection)
        XCTAssertTrue(reader.selectionMarks.isEmpty)
        XCTAssertEqual(reader.marks[7]?.count, 1)
        reader.act(.share)
        try await eventually(observed: reader.status) { reader.status == "share PDF" }
        reader.find("ebb")
        try await eventually { !reader.matches.isEmpty }
        reader.setSelection(passage())
        try await eventually { reader.selection != nil }
        reader.chooseMatch(0)
        XCTAssertNil(reader.selection)
        XCTAssertTrue(reader.selectionMarks.isEmpty)
        XCTAssertEqual(reader.marks[7]?.count, 1)
    }

    @MainActor
    func testPageTypedDuringReadIsSentWithTheCitation() async throws {
        let fixture = try Fixture()
        let reader = try await passageReader(fixture)
        reader.setSelection(passage())
        XCTAssertNil(reader.selection)
        reader.pages = "xvii"
        reader.cite()
        try await eventually(observed: reader.status) { reader.status == "cite 41" }
        XCTAssertEqual(reader.pages, "xvii")
        let actions = try String(contentsOf: fixture.root.appendingPathComponent("actions"), encoding: .utf8)
        XCTAssertTrue(actions.contains(#""text":"xvii""#))
    }

    @MainActor
    func testCommittedCitationStillRefreshesThePickerAfterClose() async throws {
        let fixture = try Fixture()
        var added = 0
        let reader = try await passageReader(fixture, connected: { true }, added: { added += 1 })
        reader.setSelection(passage(.line))
        reader.cite()
        try await eventually { FileManager.default.fileExists(atPath: fixture.root.appendingPathComponent("staged").path) }
        reader.close(rememberPlace: false)
        try await eventually { added == 1 }
        XCTAssertNil(reader.document)
    }

    func testCancelledCitationNeverStartsOnTheBusyEngineQueue() async throws {
        let fixture = try Fixture()
        let client = try await previewClient(fixture)
        let doc = try await client.open(.init(target: .file(fixture.root.appendingPathComponent("passages.pdf")))).doc
        let held = Task { try await client.goTo("hold", in: doc) }
        try await eventually { FileManager.default.fileExists(atPath: fixture.root.appendingPathComponent("held").path) }
        let cite = Task.immediate { try await client.act(.cite, page: 7, selection: nil, in: doc) }
        cite.cancel()
        try Data().write(to: fixture.root.appendingPathComponent("release"))
        _ = try await held.value
        do {
            _ = try await cite.value
            XCTFail("The cancelled citation reached the engine.")
        } catch is CancellationError {}
        XCTAssertFalse(FileManager.default.fileExists(atPath: fixture.root.appendingPathComponent("actions").path))
    }

    @MainActor
    func testPreviewConnectionDoesNotFollowTheNextPickerOpening() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library, writeCitation: { _ in 0 })
        store.present(app: nil)
        try await eventually { store.libraryReady }
        let connected = store.previewConnection
        XCTAssertTrue(connected())
        store.present(app: nil)
        XCTAssertFalse(connected())
        XCTAssertTrue(store.previewConnection())
        store.dismiss()
        await store.dismissal?.value
    }

    @MainActor
    func testCopyAndCiteCommandsWaitForTheRead() async throws {
        let fixture = try Fixture()
        let reader = try await passageReader(fixture)
        let window = NSWindow()
        for action in [PreviewAction.copy, .copyWithCitation, .citeSelection] {
            reader.setSelection(passage())
            let command = PreviewWireCommand(action: action, title: action.rawValue, with: [.text])
            XCTAssertTrue(reader.allows(command))
            reader.run(command)
            try await eventually(observed: reader.status) { reader.status == "\(action.rawValue) 41" }
        }
        reader.setSelection(passage())
        XCTAssertTrue(try reader.handle(keyEvent("c", key: 8, flags: .command, to: window)))
        try await eventually(observed: reader.status) { reader.status == "copy 41" }
    }

    @MainActor
    func testSidebarKeepsTheWaitingShareAndCitesTheDisplayedPage() async throws {
        let fixture = try Fixture()
        let reader = try await passageReader(fixture)
        reader.setSelection(passage())
        reader.run(try XCTUnwrap(reader.commands.joined().first { $0.action == .share }))
        reader.move(to: PreviewPlace(page: 8))
        try await eventually(observed: reader.status) { reader.status == "share 41" && reader.pages == "xv" }
        reader.cite()
        try await eventually(observed: reader.status) { reader.status == "cite 41" }
        reader.run(PreviewWireCommand(action: .citeSelection, title: "Cite Selection", with: [.area, .text]))
        try await eventually(observed: reader.status) { reader.status == "cite-selection 41" }
    }

    @MainActor
    func testLateShareForThePreviousPassageNeverOpensThePicker() async throws {
        let fixture = try Fixture()
        let reader = try await passageReader(fixture)
        let window = NSWindow(contentRect: CGRect(x: 0, y: 0, width: 400, height: 400), styleMask: [], backing: .buffered, defer: true)
        let shared = PreviewSharedFiles()
        reader.window = window
        reader.sharing = shared
        let share = try XCTUnwrap(reader.commands.joined().first { $0.action == .share })
        reader.setSelection(passage(.line))
        reader.run(share)
        try await eventually { FileManager.default.fileExists(atPath: fixture.root.appendingPathComponent("pending").path) }
        reader.setSelection(passage())
        reader.run(share)
        try await eventually(observed: reader.status) { reader.status == "share 41" }
        XCTAssertNotNil(window.contentView)
        XCTAssertTrue(shared.files.isEmpty)
    }

    @MainActor
    func testTheCitationGoesOnOnceItsPDFIsLinked() async throws {
        let fixture = try Fixture()
        let client = try previewClient(fixture)
        let request = PreviewOpenRequest(target: .file(fixture.root.appendingPathComponent("loose.pdf")))
        var added = 0
        let reader = PreviewReader(client: client, request: request, connectedPicker: { true }, citeAdded: { _ in added += 1 })
        reader.setDocument(try await client.open(request), compact: true)
        reader.applyOpen(request, find: nil, reopening: false)
        reader.act(.cite)
        try await eventually(observed: reader.status) { reader.linking != nil }
        reader.linking?.send(.confirm, visibleTurn: 1)
        try await eventually(observed: reader.status) { reader.linking == nil }
        XCTAssertEqual(reader.document?.title, "Tides")
        XCTAssertEqual(added, 0)
        reader.linkClosed()
        try await eventually(observed: reader.status) { added == 1 }
        reader.linkClosed()
        try await Task.sleep(for: .milliseconds(100))
        XCTAssertEqual(added, 1)
    }

    @MainActor
    func testFailedFindAndPrintedPageKeepTheReason() async throws {
        let fixture = try Fixture()
        let client = try previewClient(fixture)
        let request = PreviewOpenRequest(target: .file(fixture.root.appendingPathComponent("atlas.pdf")))
        let reader = PreviewReader(client: client, request: request)
        reader.setDocument(try await client.open(request), compact: true)
        reader.query = "harbour"
        reader.find(reader.query)
        try await eventually { !reader.searching }
        XCTAssertEqual(reader.searchFailure, "Invented page is offline")
        XCTAssertEqual(reader.matchLabel, reader.word("find-incomplete"))
        reader.find("")
        XCTAssertNil(reader.searchFailure)
        reader.printed = "xiv"
        reader.goToPrinted()
        try await eventually { reader.status == "Invented page is offline" }
    }

    @MainActor
    func testThePageFieldKeepsWhatIsTypedAndTakesTheNumberOnceKnown() async throws {
        let fixture = try Fixture()
        let client = try previewClient(fixture)
        let request = PreviewOpenRequest(target: .file(fixture.root.appendingPathComponent("atlas.pdf")))
        var added = 0
        let reader = PreviewReader(client: client, request: request, connectedPicker: { true }, citeAdded: { _ in added += 1 })
        reader.setDocument(try await client.open(request), compact: false)
        XCTAssertEqual(reader.pages, "")
        reader.pages = "chap."
        reader.cite()
        try await eventually(observed: reader.status) { reader.pagesWanted == 1 }
        XCTAssertEqual(reader.status, "Not a page number")
        XCTAssertEqual(reader.pages, "chap.")
        reader.pages = "xiv"
        reader.cite()
        try await eventually(observed: reader.status) { added == 1 && reader.pageInfo[7]?.label == "xiv" }
        XCTAssertNil(reader.status)
        XCTAssertEqual(reader.citeLabel, "Cite")
        XCTAssertEqual(reader.pageInfo[7]?.short, "xiv")
        XCTAssertEqual(reader.pages, "xiv")
        // Typed text goes away with its page.
        reader.pages = "xiv-xv"
        reader.move(to: PreviewPlace(page: 8))
        XCTAssertEqual(reader.pages, "")
        // Quick Look opens a page without a number here: it asks, and cites nothing yet.
        reader.applyOpen(PreviewOpenRequest(target: request.target, asksPage: true), find: nil, reopening: true)
        XCTAssertEqual(reader.pagesWanted, 2)
        XCTAssertEqual(reader.status, PickerWords.text(.readerPrintedTip))
        XCTAssertEqual(added, 1)
    }

    @MainActor
    func testPreviewEventsCanCompleteBeforeTheStartedReplyAndAfterACancelledJob() async throws {
        let fixture = try Fixture()
        let started = fixture.root.appendingPathComponent("started")
        let cancelled = fixture.root.appendingPathComponent("cancelled")
        let client = try previewClient(fixture)
        let first = PreviewOpenRequest(target: .file(fixture.root.appendingPathComponent("cancel.pdf")))
        let opening = Task { try await client.open(first) }
        defer { opening.cancel() }
        try await eventually { FileManager.default.fileExists(atPath: started.path) }
        opening.cancel()
        do {
            _ = try await opening.value
            XCTFail("Expected cancellation")
        } catch is CancellationError {}
        XCTAssertTrue(FileManager.default.fileExists(atPath: cancelled.path))

        let next = PreviewOpenRequest(target: .file(fixture.root.appendingPathComponent("next.pdf")))
        do {
            _ = try await client.open(next)
            XCTFail("Expected the second job's failure")
        } catch let error as PreviewFailure {
            XCTAssertEqual(error.title, "Invented Preview")
            XCTAssertTrue(error.retry)
        }

        let malformed = PreviewOpenRequest(target: .file(fixture.root.appendingPathComponent("malformed.pdf")))
        do {
            _ = try await client.open(malformed)
            XCTFail("Expected a decoding error")
        } catch is DecodingError {}
    }

    func testStalledWriteUsesOneDeadline() throws {
        let pipe = Pipe()
        let fd = pipe.fileHandleForWriting.fileDescriptor
        XCTAssertEqual(fcntl(fd, F_SETFL, O_NONBLOCK), 0)
        let frames = Frames(input: pipe.fileHandleForReading.fileDescriptor, output: fd)
        let deadline = ContinuousClock.now + .milliseconds(50)
        try withExtendedLifetime(pipe) {
            XCTAssertThrowsError(try frames.send(Data(repeating: 1, count: 1024 * 1024), until: deadline)) {
                XCTAssertEqual($0 as? LinkError, .timedOut)
            }
        }
    }

    func testABusyWordIsAskedAgainAndAnotherWindowIsNot() {
        var asked = 0
        let answered = EngineClient.settled(for: .seconds(5)) {
            asked += 1
            return asked < 3 ? .silent : .inFront(.init(path: nil, title: "Invented paper"))
        }
        guard case .inFront = answered else { return XCTFail("Word answered the third time") }
        XCTAssertEqual(asked, 3)

        asked = 0
        guard case .elsewhere = EngineClient.settled(ask: { asked += 1; return .elsewhere }) else {
            return XCTFail("Another window is in front")
        }
        XCTAssertEqual(asked, 1)
        guard case .silent = EngineClient.settled(for: .zero, ask: { .silent }) else {
            return XCTFail("A silent Word is never taken as in front")
        }
    }

    @MainActor
    func testWordWriterStaysReservedUntilItsOwnHelperFinishes() {
        let writer = WordWriter()
        let insertion = Process(), command = Process()
        XCTAssertTrue(writer.begin(insertion))
        XCTAssertTrue(writer.writing)
        XCTAssertFalse(writer.begin(command))
        XCTAssertFalse(writer.finish(command))
        XCTAssertTrue(writer.finish(insertion))
        XCTAssertTrue(writer.begin(command))
        XCTAssertFalse(writer.finish(insertion))
        XCTAssertTrue(writer.writing)
        XCTAssertTrue(writer.finish(command))
        XCTAssertFalse(writer.writing)
    }

    @MainActor
    func testWordCommandDismissesRestoreAndIgnoresItsLateExit() {
        let writer = WordWriter()
        let first = Process(), second = Process()
        var dismissed = 0
        XCTAssertTrue(writer.begin(first))
        writer.offer(first) { dismissed += 1 }
        XCTAssertFalse(writer.writing)
        XCTAssertTrue(writer.begin(second))
        XCTAssertEqual(dismissed, 1)
        XCTAssertFalse(writer.restore(first))
        XCTAssertFalse(writer.finish(first))
        XCTAssertTrue(writer.writing)
        writer.offer(second) { dismissed += 1 }
        XCTAssertFalse(writer.dismiss(first))
        XCTAssertTrue(writer.restore(second))
        XCTAssertFalse(writer.dismiss(second))
        XCTAssertFalse(writer.restore(second))
        XCTAssertFalse(writer.begin(first))
        XCTAssertTrue(writer.finish(second))
        XCTAssertEqual(dismissed, 1)
    }

    @MainActor
    func testExpiredOrFailedWordOfferCannotRestore() {
        let writer = WordWriter()
        let process = Process()
        var dismissed = 0
        XCTAssertTrue(writer.begin(process))
        writer.offer(process) { dismissed += 1 }
        XCTAssertTrue(writer.dismiss(process))
        XCTAssertFalse(writer.dismiss(process))
        XCTAssertFalse(writer.restore(process))
        XCTAssertEqual(dismissed, 1)
        XCTAssertFalse(writer.writing)
    }

    func testWordInsertionRequiresAnExplicitOutcome() {
        let cases: [(String, WordInsertion)] = [
            (#"{"outcome":"written","edited":2}"#, .written(edited: 2, stale: nil)),
            (#"{"outcome":"refused","reason":"zotero"}"#, .refused(reason: .zotero)),
            (#"{"outcome":"unconfirmed"}"#, .unconfirmed),
            ("", .unconfirmed),
            ("malformed", .unconfirmed),
        ]
        for (json, expected) in cases {
            XCTAssertEqual(WordPane.insertion(Data(json.utf8)), expected)
        }
    }

    @MainActor
    func testAppDeliveryEditorSavesAndForgetsTheRememberedApp() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let client = fixture.client()
        _ = try await client.openWhenRead(fixture.opening)
        let search = try await client.typed("north")
        let preview = try XCTUnwrap(search.screen.preview)
        let request = PickerDeliverRequest(contentHash: preview.contentHash, delivery: freshDelivery(),
                                           intent: .copy, refusal: nil, ticket: preview.ticket)
        let receipt = try await client.deliver(request) { grant in
            XCTAssertEqual(grant.plan.action, .copy)
            return 1
        }
        XCTAssertEqual(receipt?.effect, .copied(reason: nil))
        XCTAssertEqual(receipt?.show, true)
        XCTAssertEqual(receipt?.copiedText, preview.text)
        let saved = try await client.readSettings()
        let app = try XCTUnwrap(saved.appDeliveries.first)
        XCTAssertEqual(app.name, "TextEdit")
        XCTAssertEqual(app.choice, .paste)
        let changed = try await client.changeSettings(.setAppDelivery(app: app.app, choice: .copyOnly))
        XCTAssertEqual(changed.appDeliveries.first?.choice, .copyOnly)
        let forgotten = try await client.changeSettings(.setAppDelivery(app: app.app, choice: nil))
        XCTAssertTrue(forgotten.appDeliveries.isEmpty)
    }

    @MainActor
    func testCopySucceedsWhenTheDeliveryReceiptCannotBeRead() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let stopped = fixture.root.appendingPathComponent("stopped")
        let helper = fixture.root.appendingPathComponent("ibis-receipt-probe")
        let script = """
        #!/bin/sh
        [ ! -e '\(stopped.path)' ] || exit 7
        exec '\(fixture.binary.path)' "$@"
        """
        try script.write(to: helper, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: helper.path)
        let client = fixture.client(binary: helper)
        _ = try await client.openWhenRead(fixture.opening)
        let state = try await client.typed("north")
        let preview = try XCTUnwrap(state.screen.preview)
        let request = PickerDeliverRequest(contentHash: preview.contentHash, delivery: freshDelivery(),
                                           intent: .copy, refusal: nil, ticket: preview.ticket)
        var writes = 0
        let receipt = try await client.deliver(request) { grant in
            XCTAssertEqual(grant.text, preview.text)
            writes += 1
            XCTAssertTrue(FileManager.default.createFile(atPath: stopped.path, contents: nil))
            fixture.stop(signal: SIGKILL)
            return 42
        }
        XCTAssertEqual(writes, 1)
        XCTAssertEqual(receipt?.effect, .copied(reason: nil))
        XCTAssertEqual(receipt?.text, PickerWords.text(.copied))
    }

    @MainActor
    func testClosedPeerAfterWritingLeavesTheCitationCopied() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let client = fixture.client()
        _ = try await client.openWhenRead(fixture.opening)
        _ = try await client.act(.presentation(presentation: PickerPresentation(
            copy: nil, foregroundDocument: nil, hasPreviousZotero: nil, pasteReady: true, targetName: "TextEdit", wordPane: nil, zoteroPresence: nil
        )))
        let search = try await client.typed("north")
        let preview = try XCTUnwrap(search.screen.preview)
        let request = PickerDeliverRequest(contentHash: preview.contentHash, delivery: freshDelivery(), intent: .return(shown: .paste, shownReason: nil), refusal: nil, ticket: preview.ticket)
        var copied: String?
        let result = try await client.deliver(request) { grant in
            XCTAssertEqual(grant.plan.action, .paste)
            copied = grant.text
            fixture.stop(signal: SIGKILL)
            return 42
        }
        // The reason depends on whether a paste target is running on the test machine, which
        // this test does not control: no target or paste unavailable. Either way it is a copy.
        guard case .copied? = result?.effect else { return XCTFail("\(String(describing: result?.effect))") }
        XCTAssertEqual(copied, preview.text)
    }

    func testAPasteWithoutItsEngineStillReachesNativeAsACopy() {
        var calls: [(receipt: UInt32, withoutPeer: Bool)] = []
        let result = EngineClient.paste(42, on: ClosedLink()) { receipt, peer, peerOpen in
            calls.append((receipt, peer == nil && peerOpen == nil))
            return .copied(reason: nil)
        }
        XCTAssertEqual(result, .copied(reason: nil))
        XCTAssertEqual(calls.map(\.receipt), [42], "Native must hear of the receipt to drop the transient marker.")
        XCTAssertEqual(calls.map(\.withoutPeer), [true], "No key is posted without a live engine.")
        // Native refuses a paste with no engine and keeps the citation copied.
        XCTAssertEqual(EngineClient.paste(42, on: ClosedLink()), .copied(reason: .pasteUnavailable))
    }

    @MainActor
    func testPracticeCompletesWithoutSavingAndReturnsToLibraryOpening() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let picker = fixture.client()
        let settings = fixture.client()
        let opening = PickerOpenRequest(app: nil, appRun: nil, choose: nil, editor: nil, file: nil, historyDocument: nil, identity: nil, language: .enUS, practice: nil,
                                        presentation: nil, reload: nil, resume: nil, site: nil, summoned: false, writerToken: nil)
        let regular = try await picker.openWhenRead(opening)
        XCTAssertEqual(regular.libraries.map(\.kind), [], "Nothing is chosen for the person.")
        let practice = try await picker.openPractice(.enUS)
        XCTAssertEqual(practice.state.query, "")
        let search = try await picker.practice(.type(query: "shannon"))
        XCTAssertEqual(search.preview?.text, "(Shannon, 1948)")
        XCTAssertNil(search.state.screen.preview)
        let completed = try await picker.practice(.complete)
        XCTAssertEqual(completed.completed, "(Shannon, 1948)")
        XCTAssertNil(completed.state.screen.preview)
        let beforeChoice = try await settings.readSettings()
        XCTAssertTrue(beforeChoice.libraries.isEmpty)
        XCTAssertFalse(FileManager.default.fileExists(atPath: fixture.settings.path))

        let capture = PickerCapturePolicyRequest(app: "com.apple.TextEdit", identity: nil)
        do {
            _ = try await picker.requestPickerCapturePolicy(capture)
            XCTFail("An active practice connection must refuse ordinary capture.")
        } catch let error as EngineClient.Rejected {
            XCTAssertEqual(error.code, -32601)
        }
        do {
            _ = try await picker.act(.dismiss)
            XCTFail("An active practice connection must refuse ordinary dismissal.")
        } catch let error as EngineClient.Rejected {
            XCTAssertEqual(error.code, -32601)
        }

        try await picker.leavePractice()
        _ = try await picker.requestPickerCapturePolicy(capture)
        let resuming = PickerOpenRequest(app: capture.app, appRun: nil, choose: nil, editor: nil, file: nil, historyDocument: nil, identity: nil, language: .enUS, practice: nil,
                                         presentation: nil, reload: nil, resume: true, site: nil, summoned: false, writerToken: nil)
        let empty = try await picker.openWhenRead(resuming)
        XCTAssertEqual(empty.libraries.map(\.kind), [], "Nothing is chosen for the person.")
        _ = try await settings.chooseLibrary(fixture.library)

        let reopenedPicker = fixture.client()
        let reopened = try await reopenedPicker.openWhenRead(opening)
        XCTAssertEqual(reopened.libraries.first?.condition, .ready)
        let real = try await reopenedPicker.typed("north")
        XCTAssertEqual(real.screen.preview?.text, "(Vale, 2024)")
    }

    @MainActor
    func testSavedLibrarySurvivesNewClientAndRejectedReplacement() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let settings = fixture.client()
        let opening = PickerOpenRequest(app: nil, appRun: nil, choose: nil, editor: nil, file: nil, historyDocument: nil, identity: nil, language: .enUS, practice: nil,
                                        presentation: nil, reload: nil, resume: nil, site: nil, summoned: nil, writerToken: nil)
        let empty = try await settings.openWhenRead(opening)
        XCTAssertEqual(empty.libraries.map(\.kind), [], "Nothing is chosen for the person.")
        let saved = try await settings.chooseLibrary(fixture.library)
        XCTAssertEqual(saved.libraries.first?.name, fixture.library.deletingPathExtension().lastPathComponent)
        XCTAssertEqual(saved.libraries.first?.missing, false)

        let picker = fixture.client()
        let opened = try await picker.openWhenRead(opening)
        XCTAssertEqual(opened.libraries.first?.name, fixture.library.lastPathComponent)
        XCTAssertEqual(opened.libraries.first?.condition, .ready)
        XCTAssertEqual(opened.formats.first { $0.id == "apa" }?.group, "Citation styles")
        XCTAssertEqual(opened.formats.first { $0.id == "pandoc" }?.group, "Key formats")
        _ = try await picker.act(.useFormat(id: "apa"))
        let reply = try await picker.typed("north")
        XCTAssertNotNil(reply.screen.sections.first?.rows.first)
        let preview = try XCTUnwrap(reply.screen.preview)
        let missing = fixture.root.appendingPathComponent("Missing.csljson")
        let malformed = fixture.root.appendingPathComponent("Malformed.csljson")
        try Data("[{".utf8).write(to: malformed)
        for replacement in [missing, malformed] {
            do {
                _ = try await picker.chooseLibrary(replacement)
                XCTFail("An invalid replacement must not become the saved library.")
            } catch {
                let after = try await picker.readSettings()
                XCTAssertEqual(after.libraries.map(\.file), saved.libraries.map(\.file))
            }
        }
        let request = PickerDeliverRequest(contentHash: preview.contentHash, delivery: freshDelivery(), intent: .copy, refusal: nil, ticket: preview.ticket)
        let delivered = try await picker.deliver(request) { grant in
            XCTAssertEqual(grant.text, preview.text)
            return 1
        }
        XCTAssertNotNil(delivered)

        try FileManager.default.moveItem(at: fixture.library, to: missing)
        let moved = try await settings.readSettings()
        XCTAssertEqual(moved.libraries.first?.missing, true)
        // Ibis keeps no copy of the references, so the picker offers to find the file.
        let lost = try await fixture.client().openWhenRead(opening)
        XCTAssertEqual(lost.libraries.first?.condition, .missing)
        XCTAssertEqual(lost.state.screen.empty?.kind, .missing)
        XCTAssertEqual(lost.state.screen.empty?.primary?.id, .locateLibrary)
        let recovered = try await settings.chooseLibrary(missing)
        XCTAssertEqual(recovered.libraries.first?.name, missing.deletingPathExtension().lastPathComponent)
        let reopened = try await fixture.client().openWhenRead(opening)
        XCTAssertEqual(reopened.libraries.first?.condition, .ready)
    }

    @MainActor
    func testShortcutWriteConfirmsOnlyMatchingReadbackAndNeverReplays() async throws {
        let fixture = try Fixture()
        let helper = fixture.root.appendingPathComponent("settings-engine")
        let calls = fixture.root.appendingPathComponent("calls")
        let binding = "Control+F18"
        try await writeSettingsReplies(["saved": ["shortcut": binding]], in: fixture)
        try (relayFixture + #"""
        read_request || exit 1
        case "$request" in
          *'"set-shortcut"'*)
            echo write >> calls
            case "$request" in
              *Rejected*) reply='{"jsonrpc":"2.0","id":'"$id"',"error":{"code":-32602,"message":"Rejected","data":{"code":"bad-input","text":"The input is not valid."}}}' ;;
              *) exit 0 ;;
            esac ;;
          *'"settings'*'read"'*)
            echo read >> calls
            reply='{"jsonrpc":"2.0","id":'"$id"',"result":'"$(cat saved)"'}' ;;
          *) exit 1 ;;
        esac
        send_reply
        """#).write(to: helper, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: helper.path)
        for requested in [binding, "Control+F17", "Rejected"] {
            let client = fixture.client(binary: helper)
            do {
                let saved = try await client.setShortcut(requested)
                XCTAssertEqual(requested, binding)
                XCTAssertEqual(saved.shortcut, binding)
            } catch is EngineClient.Rejected {
                XCTAssertEqual(requested, "Rejected")
            } catch let error as LinkError {
                XCTAssertEqual(requested, "Control+F17")
                XCTAssertEqual(error, .disconnected)
            }
        }
        XCTAssertEqual(try String(contentsOf: calls, encoding: .utf8), "write\nread\nwrite\nread\nwrite\n")
    }

    @MainActor
    func testSettingsFormConfirmsLostPreferenceReply() async throws {
        let fixture = try Fixture()
        let helper = fixture.root.appendingPathComponent("preferences-engine")
        let calls = fixture.root.appendingPathComponent("calls")
        try await writeSettingsReplies([
            "initial": [:],
            "saved": ["preferences": ["appearance": "dark", "density": "large", "text_size": "larger", "paste": false]],
        ], in: fixture)
        try (relayFixture + #"""
        while read_request; do
          case "$request" in
            *'"set"'*) echo write >> calls; exit 0 ;;
          esac
          if grep -q write calls 2>/dev/null; then
            # The first write committed, but its reply and two readbacks disconnect.
            if [ "$(grep -c '^write$' calls)" -eq 1 ] && [ "$(grep -c '^drop$' calls)" -lt 2 ]; then
              echo drop >> calls
              exit 0
            fi
            result=saved
          else
            result=initial
          fi
          echo read >> calls
          reply='{"jsonrpc":"2.0","id":'"$id"',"result":'"$(cat "$result")"'}'
          send_reply
        done
        """#).write(to: helper, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: helper.path)
        var applied = 0
        let preferences = SettingsModel(engine: fixture.client(binary: helper)) { _ in applied += 1 }
        preferences.read()
        try await eventually { !preferences.busy }
        XCTAssertEqual(preferences.saved?.preferences.textSize, .default)

        preferences.change(.textSize, .choice(TextSize.larger))
        try await eventually { !preferences.busy }
        XCTAssertEqual(preferences.saved?.preferences.textSize, .larger)
        XCTAssertNil(preferences.problem)
        XCTAssertEqual(applied, 2)

        // The engine saved something, but not the requested value.
        preferences.change(.paste, .boolean(true))
        try await eventually { !preferences.busy }
        XCTAssertEqual(preferences.problem, PickerWords.text(.settingsSaveFailed))
        XCTAssertEqual(preferences.saved?.preferences.paste, false)
        XCTAssertEqual(applied, 3)
        XCTAssertEqual(try String(contentsOf: calls, encoding: .utf8), "read\nwrite\ndrop\ndrop\nread\nwrite\nread\nread\n")
    }

    @MainActor
    func testAdvancedRowsOpenTheSettingsFileAndResetKeepsTheLibrary() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        _ = try await engine.chooseLibrary(fixture.library)
        _ = try await engine.setPreference(.paste, .boolean(false))
        _ = try await engine.setPreference(.textSize, .choice(TextSize.larger))
        var opened: [URL] = []
        var applied: [SettingsResult] = []
        let preferences = SettingsModel(engine: engine, openFile: { opened.append($0) }) {
            applied.append($0)
        }

        preferences.openSettingsFile()
        try await eventually { !preferences.busy && !opened.isEmpty }
        XCTAssertEqual(opened.map(\.lastPathComponent), ["settings.json"])
        XCTAssertTrue(FileManager.default.fileExists(atPath: fixture.settings.path))

        preferences.resetAll()
        try await eventually { !preferences.busy && applied.count == 1 }
        let reset = try XCTUnwrap(preferences.saved)
        XCTAssertTrue(reset.preferences.paste)
        XCTAssertEqual(reset.preferences.textSize, .default)
        XCTAssertEqual(reset.libraries.count, 1, "the library stays chosen")

        // A file that no longer reads can still be opened for repair, and is left as it was.
        try "{ incomplete".write(to: fixture.settings, atomically: true, encoding: .utf8)
        preferences.read()
        try await eventually { !preferences.busy && preferences.saved == nil && preferences.file?.note != nil }
        XCTAssertNotNil(preferences.problem)
        preferences.openSettingsFile()
        try await eventually { opened.count == 2 }
        XCTAssertEqual(try String(contentsOf: fixture.settings, encoding: .utf8), "{ incomplete")
    }

    @MainActor
    func testLostSettingsRepliesRetryOnlyReads() async throws {
        let fixture = try Fixture()
        let helper = fixture.root.appendingPathComponent("lost-reply-engine")
        let calls = fixture.root.appendingPathComponent("calls")
        let mutations = fixture.root.appendingPathComponent("mutations")
        try await writeSettingsReplies([
            "read": [:],
            "discover": ["zotero_presence": "available"],
            "set": ["preferences": ["paste": false]],
            "choose-file": ["libraries": [["name": "invented.bib", "file": "/invented.bib", "missing": false,
                                          "reload_after_settings": true, "status": "Opens with the picker"]]],
            "choose-zotero": ["libraries": [["name": "Zotero", "missing": false,
                                            "reload_after_settings": true, "status": "Opens with the picker"]]],
        ], in: fixture)
        try (relayFixture + #"""
        read_request || exit 1
        case "$request" in
          *'"settings'*'change"'*)
            case "$request" in
              *'"set"'*) operation=set ;;
              *'"choose-file"'*) operation=choose-file ;;
              *'"choose-zotero"'*) operation=choose-zotero ;;
              *'"restore-nightly"'*) operation=restore-nightly ;;
              *) exit 1 ;;
            esac
            echo "$operation" >> calls
            echo "$operation" >> mutations
            exit 0 ;;
          *'"settings'*'read"'*)
            case "$request" in
              *'"discover"'*) operation=discover ;;
              *'"read"'*) operation=read ;;
              *) exit 1 ;;
            esac
            # Drop the first read reply when testing a read on its own.
            if [ ! -s calls ]; then
              echo "$operation" >> calls
              exit 0
            fi
            echo "$operation" >> calls ;;
          *) exit 1 ;;
        esac
        result=$operation
        mutation=$(tail -n 1 mutations)
        case "$mutation" in
          set|choose-file) result=$mutation ;;
          choose-zotero|restore-nightly) result=choose-zotero ;;
        esac
        reply='{"jsonrpc":"2.0","id":'"$id"',"result":'"$(cat "$result")"'}'
        send_reply
        """#).write(to: helper, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: helper.path)

        for operation in ["read", "discover", "set", "choose-file", "choose-zotero", "restore-nightly"] {
            try Data().write(to: calls)
            try Data().write(to: mutations)
            let client = fixture.client(binary: helper)
            let expectedCalls: [String]
            let expectedMutations: [String]
            switch operation {
            case "read":
                let saved = try await client.readSettings()
                XCTAssertTrue(saved.preferences.paste)
                expectedCalls = [operation, operation]
                expectedMutations = []
            case "discover":
                let found = try await client.discoverZotero()
                XCTAssertEqual(found.zoteroPresence, .available)
                expectedCalls = [operation, operation]
                expectedMutations = []
            case "set":
                let saved = try await client.setPreference(.paste, .boolean(false))
                XCTAssertFalse(saved.preferences.paste)
                expectedCalls = [operation, "read"]
                expectedMutations = [operation]
            case "choose-file":
                let file = URL(fileURLWithPath: "/invented.bib")
                let saved = try await client.chooseLibrary(file)
                XCTAssertEqual(saved.libraries.first?.file, file.path)
                expectedCalls = [operation, "read"]
                expectedMutations = [operation]
            default:
                do {
                    _ = try await client.chooseZotero(restoreNightly: operation == "restore-nightly")
                    XCTFail("A generic Zotero snapshot cannot confirm an exact lost choice.")
                } catch let error as LinkError {
                    XCTAssertEqual(error, .disconnected)
                }
                let actual = try await client.readSettings()
                XCTAssertEqual(actual.libraries.first?.name, "Zotero")
                expectedCalls = [operation, "read"]
                expectedMutations = [operation]
            }
            XCTAssertEqual(try String(contentsOf: calls, encoding: .utf8).split(separator: "\n").map(String.init), expectedCalls)
            XCTAssertEqual(try String(contentsOf: mutations, encoding: .utf8).split(separator: "\n").map(String.init), expectedMutations)
        }
    }

    /// Keep the complete reply current while the stand-ins vary only the saved choices.
    private func writeSettingsReplies(_ replies: [String: [String: Any]], in fixture: Fixture) async throws {
        try fixture.identifyDaemon()
        let saved = try await fixture.client().readSettings()
        let base = try XCTUnwrap(JSONSerialization.jsonObject(with: JSONEncoder().encode(saved)) as? [String: Any])
        for (name, fields) in replies {
            let result = base.merging(fields) { original, replacement in
                if let original = original as? [String: Any], let replacement = replacement as? [String: Any] {
                    return original.merging(replacement) { _, new in new }
                }
                return replacement
            }
            let data = try JSONSerialization.data(withJSONObject: result)
            // A failed confirmation read rethrows the original disconnect, hiding a malformed fixture.
            _ = try JSONDecoder().decode(SettingsResult.self, from: data)
            try data.write(to: fixture.root.appendingPathComponent(name))
        }
    }

    @MainActor
    func testFormatChoicesStayWithTheCapturedAppOrSite() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let client = fixture.client()
        let text = fixture.opening
        let initial = try await client.openWhenRead(text).formatScope
        let storedReply = try await client.changeFormat(
            .remember(expected: initial, format: "modern-language-association"), for: text
        )
        let stored = try XCTUnwrap(storedReply.formatScope)
        XCTAssertEqual(stored.format, "modern-language-association")
        XCTAssertEqual(stored.from, .app)
        XCTAssertEqual(stored.rememberedFor, text.app)

        func browser(_ site: String) -> PickerOpenRequest {
            PickerOpenRequest(app: "com.apple.Safari", appRun: nil, choose: nil, editor: nil, file: fixture.library.path, historyDocument: nil, identity: nil, language: .enUS, practice: nil,
                              presentation: nil, reload: nil, resume: nil, site: site, summoned: nil, writerToken: nil)
        }
        let overleaf = browser("overleaf.com")
        let googleDocs = browser("docs.google.com")
        let latex = try await client.openWhenRead(overleaf).formatScope
        XCTAssertEqual(latex.remembersFor, "overleaf.com")
        XCTAssertNil(latex.rememberedFor)
        let savedSiteReply = try await client.changeFormat(
            .remember(expected: latex, format: "pandoc"), for: overleaf
        )
        let savedSite = try XCTUnwrap(savedSiteReply.formatScope)
        XCTAssertEqual(savedSite.rememberedFor, "overleaf.com")
        let docs = try await client.openWhenRead(googleDocs).formatScope
        XCTAssertEqual(docs.format, "apa")
        XCTAssertNil(docs.rememberedFor)
        do {
            _ = try await client.changeFormat(
                .forget(expected: savedSite), for: overleaf
            )
            XCTFail("An earlier opening must never change the new destination.")
        } catch { }

        let unknown = try await client.openWhenRead(browser("unlisted.invalid")).formatScope
        XCTAssertEqual(unknown.remembersFor, "com.apple.Safari")
        let otherClient = fixture.client()
        let reopened = try await otherClient.openWhenRead(overleaf).formatScope
        XCTAssertEqual(reopened, savedSite)
        let resetReply = try await otherClient.changeFormat(
            .forget(expected: reopened), for: overleaf
        )
        let reset = try XCTUnwrap(resetReply.formatScope)
        XCTAssertEqual(reset, latex)
        let originalApp = try await otherClient.openWhenRead(text).formatScope
        XCTAssertEqual(originalApp, stored)
        _ = try await client.openWhenRead(text)
        let search = try await client.typed("north")
        XCTAssertEqual(search.format, originalApp.format)
        let preview = try XCTUnwrap(search.screen.preview)
        let changedReply = try await otherClient.changeFormat(
            .remember(expected: originalApp, format: "apa"), for: text
        )
        let changed = try XCTUnwrap(changedReply.formatScope)
        do {
            _ = try await client.deliver(
                PickerDeliverRequest(contentHash: preview.contentHash, delivery: freshDelivery(), intent: .copy, refusal: nil, ticket: preview.ticket)
            ) { _ in
                XCTFail("An outdated saved format must never receive a delivery grant.")
                return 0
            }
            XCTFail("The daemon must refuse an outdated preview.")
        } catch let error as LinkError {
            XCTAssertEqual(error, .changed)
        }
        let refreshed = try await client.readFormat(for: text).formatScope
        XCTAssertEqual(refreshed, changed)
    }

    @MainActor
    func testGuardedDeliveryConsumesPreviewAndObservesRevocation() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let client = fixture.client()
        let opened = try await client.openWhenRead(fixture.opening)
        XCTAssertTrue(opened.libraries.first?.condition == .ready)
        XCTAssertTrue(opened.pasteEnabled)
        let initial = opened.state
        XCTAssertEqual(initial.screen.sections.first?.kind, .recentlyAdded)
        let row = try XCTUnwrap(initial.screen.sections.first?.rows.first)
        XCTAssertEqual(initial.highlight, row.id)
        XCTAssertEqual(row.title, "Invented lanterns of North Quay")
        XCTAssertEqual(row.authors, ["Mira Vale"])
        XCTAssertEqual(row.year, "2024")
        XCTAssertEqual(row.journal, "Journal of Imaginary Cities")
        let details = PickerDetails(form: .narrative, locator: Locator(term: .page, value: "chapter 12"),
                                    prefix: nil, suffix: nil)
        let editedState = try await client.act(.useFormat(id: "apa"))
        let edited = try await client.act(.details(details: details, keepSearch: nil, target: editedState.citation[0].editTarget))
        XCTAssertEqual(edited.citation.map(\.added), [true])
        let preview = try XCTUnwrap(edited.screen.preview)
        XCTAssertTrue(preview.text.contains("chapter 12"), preview.text)
        // Browsing beside an added reference keeps the citation; the newest
        // render carries the ticket that delivers it.
        let browse = try await client.typed("bridges")
        XCTAssertNotEqual(browse.screen.sections.first?.rows.first?.id, row.id)
        let browsed = try await client.typed("")
        XCTAssertEqual(browsed.citation.map(\.row.id), [row.id])
        let current = try XCTUnwrap(browsed.screen.preview)
        XCTAssertEqual(current.text, preview.text)

        let preferences = fixture.client()
        let disabled = try await preferences.setPreference(.paste, .boolean(false))
        XCTAssertFalse(disabled.preferences.paste)

        let request = PickerDeliverRequest(contentHash: current.contentHash, delivery: freshDelivery(), intent: .return(shown: .paste, shownReason: nil), refusal: nil, ticket: current.ticket)
        let settingsLock = fixture.settings.deletingPathExtension().appendingPathExtension("json.lock").path
        let copied = try await client.deliver(request) { grant in
            XCTAssertEqual(grant.plan.action, .copy)
            XCTAssertEqual(grant.text, current.text)
            // An APA narrative citation has no italics or links, so it goes as
            // plain text and the app keeps the font at its cursor (#2788).
            XCTAssertNil(grant.html)
            XCTAssertNil(grant.rtf)
            let fd = open(settingsLock, O_RDONLY)
            XCTAssertGreaterThanOrEqual(fd, 0)
            if fd >= 0 {
                XCTAssertEqual(flock(fd, LOCK_EX | LOCK_NB), -1)
                XCTAssertEqual(errno, EWOULDBLOCK)
                close(fd)
            }
            return 1 // The test acknowledges a copy without changing the system clipboard.
        }
        XCTAssertNotNil(copied)
        let recents = try await client.openWhenRead(fixture.opening).state
        XCTAssertEqual(recents.screen.sections.map(\.kind), [.citedHere, .recentlyAdded])
        XCTAssertEqual(recents.screen.sections.first?.rows.map(\.id), [row.id])

        do {
            _ = try await client.deliver(request) { _ in
                XCTFail("A spent preview must not publish clipboard content.")
                return 0
            }
            XCTFail("The engine accepted a spent preview.")
        } catch {
            XCTAssertEqual((error as? EngineClient.Rejected)?.data.code, .alreadyDelivered)
        }

        let copyOnly = try await client.openWhenRead(fixture.opening)
        XCTAssertFalse(copyOnly.pasteEnabled)
        let copyPreviewReplyState = try await client.act(.useFormat(id: "apa"))
        let copyPreviewReply = try await client.act(.details(details: details, keepSearch: nil, target: copyPreviewReplyState.citation[0].editTarget))
        let copyPreview = try XCTUnwrap(copyPreviewReply.screen.preview)
        let enabled = try await preferences.setPreference(.paste, .boolean(true))
        XCTAssertTrue(enabled.preferences.paste)
        let copyRequest = PickerDeliverRequest(contentHash: copyPreview.contentHash, delivery: freshDelivery(), intent: .return(shown: .paste, shownReason: nil), refusal: nil, ticket: copyPreview.ticket)
        let result = try await client.deliver(copyRequest) { grant in
            XCTAssertEqual(grant.plan.action, .copy, "A new preference must not enable paste for an old opening.")
            return 1
        }
        XCTAssertNotNil(result)
        let reopened = try await client.openWhenRead(fixture.opening)
        XCTAssertTrue(reopened.pasteEnabled)
    }

    @MainActor
    func testReadReconnectsAfterCrashAndNewerBuildWins() async throws {
        let fixture = try Fixture()
        let original = try fixture.identifyDaemon()
        let client = fixture.client()
        _ = try await client.openWhenRead(fixture.opening)
        let before = try await client.typed("north")

        _ = try await client.act(.add(details: nil, shown: before.revision))
        fixture.stop(signal: SIGKILL)
        // The added reference went with the old session: an intent is refused
        // rather than applied to a new, empty one, until the shell opens again.
        do {
            _ = try await client.typed("north")
            XCTFail("An intent replayed into a new session.")
        } catch {
            XCTAssertEqual(error as? LinkError, .changed)
        }
        let reopened = try await client.openWhenRead(fixture.opening)
        XCTAssertTrue(reopened.state.citation.allSatisfy { !$0.added })
        let recovered = try await client.typed("north")
        XCTAssertEqual(recovered.screen.sections, before.screen.sections)
        let restarted = try fixture.identifyDaemon()
        XCTAssertNotEqual(original, restarted)

        // An update in place: a newer build in the same folder takes over its engine.
        let newerBinary = fixture.binary.deletingLastPathComponent()
            .appendingPathComponent("ibis-newer-\(fixture.root.lastPathComponent)")
        try FileManager.default.copyItem(at: fixture.binary, to: newerBinary)
        defer { try? FileManager.default.removeItem(at: newerBinary) }
        let modified = try XCTUnwrap(FileManager.default.attributesOfItem(atPath: fixture.binary.path)[.modificationDate] as? Date)
        try FileManager.default.setAttributes([.modificationDate: modified.addingTimeInterval(60)],
                                              ofItemAtPath: newerBinary.path)
        let upgraded = fixture.client(binary: newerBinary)
        _ = try await upgraded.openWhenRead(fixture.opening)
        let upgradedRows = try await upgraded.typed("north")
        XCTAssertEqual(upgradedRows.screen.sections, before.screen.sections)
        let replacement = try fixture.identifyDaemon(binary: newerBinary)
        XCTAssertNotEqual(replacement, restarted)

        // The older client leaves the newer engine running and reopens on one of its own.
        _ = try? await client.typed("north")
        _ = try await client.openWhenRead(fixture.opening)
        let older = try await client.typed("north")
        XCTAssertEqual(older.screen.sections, before.screen.sections)
        XCTAssertEqual(try fixture.identifyDaemon(binary: newerBinary), replacement)
    }
}

extension EngineClientTests {
    func testCliSettingsEditWakesAppSubscription() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let settings = engine.separateConnection()
        let before = try await settings.readSettings()
        let showYear = !before.preferences.rowYear
        let changes = try await engine.settingsChanges()
        let initial = expectation(description: "initial settings snapshot")
        let changed = expectation(description: "external settings change")
        let listener = Task {
            var updates = changes.makeAsyncIterator()
            guard try await updates.next() != nil else { return }
            initial.fulfill()
            guard try await updates.next() != nil else { return }
            changed.fulfill()
        }
        defer { listener.cancel() }
        await fulfillment(of: [initial], timeout: 5)

        let command = Process()
        command.executableURL = fixture.binary
        command.environment = fixture.sealed
        command.arguments = ["settings", "set", "row_year", showYear ? "true" : "false"]
        command.standardOutput = FileHandle.nullDevice
        try command.run()
        command.waitUntilExit()
        XCTAssertEqual(command.terminationStatus, 0)
        await fulfillment(of: [changed], timeout: 5)
        let after = try await settings.readSettings()
        XCTAssertEqual(after.preferences.rowYear, showYear)
    }

    /// With no daemon to be had, an engine of the app's own answers the same turns.
    func testAPrivateEngineAnswersPickerTurnsOnItsStandardStreams() throws {
        let fixture = try Fixture()
        let changed = expectation(description: "scene for typed text")
        let engine = try EngineProcess(binary: fixture.binary, configuration: fixture.configuration, arguments: ["__picker_stdio"]) {
            guard case let .success(data) = $0,
                  let frame = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
                  let event = frame["params"] as? [String: Any],
                  let scene = event["scene"] as? [String: Any],
                  let field = scene["field"] as? [String: Any],
                  field["typed"] as? Int == 1, scene["main"] is String else { return }
            changed.fulfill()
        }
        func call(_ id: Int, _ method: String, _ params: [String: Any]) throws -> [String: Any] {
            let request: [String: Any] = ["jsonrpc": "2.0", "id": id, "method": method, "params": params]
            try engine.send(JSONSerialization.data(withJSONObject: request))
            let reply = try XCTUnwrap(JSONSerialization.jsonObject(with: engine.receive()) as? [String: Any])
            XCTAssertEqual(reply["id"] as? Int, id)
            return try XCTUnwrap(reply["result"] as? [String: Any], "\(reply)")
        }
        _ = try call(0, "changes/subscribe", [:])
        let opened = try call(1, "library/open", ["app": NSNull(), "file": fixture.library.path, "language": "en-US"])
        XCTAssertNil(opened["state"])
        let revision = try XCTUnwrap(opened["revision"])
        _ = try call(2, "picker/typed", ["opening": revision, "number": 1, "text": "north"])
        wait(for: [changed], timeout: 10)
        XCTAssertTrue(engine.peerIsOpen)
    }
}

/// A new delivery id, as the picker makes one for each Return.
private func freshDelivery() -> DeliveryId {
    UUID().uuidString.replacingOccurrences(of: "-", with: "").lowercased()
}

private let relayFixture = #"""
#!/bin/sh
export LC_ALL=C
[ "$1" = __picker_daemon ] && [ "$2" = --app ] || exit 69
cd "$(dirname "$0")" || exit 1
send_reply() {
  envelope='{"channel":'"$channel"',"frame":'"$reply"'}'
  printf 'Content-Length: %s\r\n\r\n%s' "${#envelope}" "$envelope"
}
read_request() {
  while IFS= read -r header && IFS= read -r separator; do
    count=$(printf '%s' "$header" | tr -dc '0-9')
    request=$(dd bs=1 count="$count" 2>/dev/null)
    channel=$(printf '%s' "$request" | sed -n 's/.*"channel":\([0-9][0-9]*\).*/\1/p')
    id=$(printf '%s' "$request" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
    [ -n "$id" ] || continue
    case "$request" in
      *'changes'*'subscribe"'*)
        reply='{"jsonrpc":"2.0","id":'"$id"',"result":{}}'
        send_reply ;;
      *) return 0 ;;
    esac
  done
  return 1
}
"""# + "\n"

private final class ClosedLink: EngineLink {
    var deadline = ContinuousClock.now
    func send(_ body: Data) throws { throw LinkError.changed }
    func receive() throws -> Data { throw LinkError.changed }
    var peerIsOpen: Bool { false }
}
