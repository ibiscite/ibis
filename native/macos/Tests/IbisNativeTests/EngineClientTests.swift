import AppKit
import CIbisNative
import Darwin
import Foundation
import XCTest
@testable import IbisNative

final class EngineClientTests: XCTestCase {
    func testQuitWaitsForEverySaveAndHearsOfOneThatFailed() {
        let failed = Save.failed
        var first: Save? = Save(), second: Save? = Save()
        first?.end()
        first = nil
        XCTAssertNil(first)
        XCTAssertTrue(Save.underWay)
        XCTAssertEqual(Save.failed, failed)
        // Refused, or its connection ended: it was let go without an answer.
        second = nil
        XCTAssertNil(second)
        XCTAssertFalse(Save.underWay)
        XCTAssertEqual(Save.failed, failed + 1)
    }

    @MainActor
    func testHeldWordWritePrecedesItsMatchingReceipt() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let document = fixture.root.appendingPathComponent("invented-document")
        let client = fixture.client()
        let presentation = PickerPresentation(copy: nil, copyFile: nil, crashReport: nil, document: nil, foregroundDocument: nil, hasPreviousZotero: nil,
                                              offerLogin: false, pasteReady: true, shareFile: nil, targetName: nil, text: nil, updateReady: nil,
                                              wordPane: nil, zoteroPresence: nil)
        let opening = PickerOpenRequest(app: "com.microsoft.Word", appRun: nil, choose: nil, editor: nil, file: fixture.library.path,
                                        historyDocument: nil, identity: nil, language: .enUS, practice: nil, presentation: presentation,
                                        reload: nil, resume: nil, site: nil, summoned: nil, vault: nil, writerToken: nil)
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
            let before = try await client.sendRead(WriteLookupMethod.self, .init(operation: news.id))
            XCTAssertEqual(before.outcome.status, .unknown)
            XCTAssertTrue(FileManager.default.createFile(atPath: document.path, contents: Data("Vale".utf8)))
            let outcome = PickerOutcome.delivered(effect: .wordInserted, word: .written(edited: 0, stale: nil))
            try await client.pickerInput(PickerDoneMethod.self, .init(id: news.id, outcome: outcome))
            let recorded = try await client.sendRead(WriteLookupMethod.self, .init(operation: news.id))
            XCTAssertEqual(recorded.outcome.status, .committed)
            XCTAssertEqual(recorded.outcome.effect, .wordInserted)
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
          printf 'Content-Length: %s\r\n\r\n%s' "${#1}" "$1"
        }
        page=7 y=0 field=xiv submit=cite share=true selection=null search=0 more=null hits=false active=null
        while IFS= read -r header && IFS= read -r separator; do
          count=$(printf '%s' "$header" | tr -dc '0-9')
          request=$(dd bs=1 count="$count" 2>/dev/null | sed 's#\\/#/#g')
          id=$(printf '%s' "$request" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
          # Swift writes the fields in any order.
          case "$request" in
            *'"changes/subscribe"'*)
              result='{}'
              case "$request" in
                *'"desktop":true'*)
                  touch desktop
                  send '{"jsonrpc":"2.0","method":"ibis/changed","params":{"kind":"quote-offer","label":"Read the passage","offer":"invented"}}' ;;
                *) subscribed=yes ;;
              esac ;;
            *'"kind":"quote"'*)
              [ -f desktop ] && [ "$subscribed" = yes ] || exit 8
              case "$request" in
                *'"library_file"'*|*'"printed"'*|*'"words"'*|*'"handoff"'*|*'"peek"'*) exit 9 ;;
                *'"offer":"invented"'*) ;;
                *) exit 10 ;;
              esac
              page=8 y=2500
              result='{"kind":"started","job":14}'
              send '{"jsonrpc":"2.0","method":"ibis/changed","params":{"kind":"preview","job":14,"reply":{"kind":"open","value":{"doc":4,"identity":"tides","handle_key":"quote","pages":9,"title":"Tides","anchor":{"place":{"page":8,"y":2500},"revision":"spring"}}}}}' ;;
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
              field=
              result='{"kind":"open","value":{"doc":1,"identity":"atlas","handle_key":"first","pages":9,"title":"Atlas","anchor":{"place":{"page":7,"y":0},"revision":"spring"}}}' ;;
            *'"preview/find"'*'"question":7'*|*'"question":7'*'"preview/find"'*)
              more=null hits=true
              result='{"kind":"hits","value":{"review":false,"done":true,"searched_pages":9,"hits":[{"place":{"page":7,"y":0},"rects":[{"top":1,"left":1,"right":20,"bottom":20}],"snippet":"ebb"}]}}' ;;
            *'"printed":"hold"'*)
              touch held
              while [ ! -e release ] && [ -d "$PWD" ]; do sleep 0.01; done
              result='{"kind":"go-to","value":{"kind":"page","page":7}}' ;;
            *'"preview/find"'*|*'"preview/go-to"'*)
              result='{"kind":"failure","message":"Invented page is offline","no_pdf":false,"title":"Atlas","retry":true}' ;;
            *'"preview/place"'*)
              doc=$(printf '%s' "$request" | sed -n 's/.*"doc":\([0-9]*\).*/\1/p')
              case "$request" in
                *'"kind":"field"'*)
                  printf '%s\n' "$request" >> fields
                  field=$(printf '%s' "$request" | sed -n 's/.*"text":"\([^"]*\)".*/\1/p') ;;
                *'"kind":"find"'*)
                  search=$((search+1))
                  case "$request" in
                    *'"query":"ebb"'*) more=7 ;;
                    *'"query":""'*) more=null ;;
                    *) more=8 ;;
                  esac ;;
                *'"kind":"match"'*) active=0 ;;
                *'"kind":"jump"'*'"page":8'*|*'"page":8'*'"kind":"jump"'*)
                  page=8 y=0
                  if [ "$doc" = 1 ]; then field=; else field=xv; fi ;;
              esac
              result='{"kind":"screen","value":{"doc":'"$doc"',"number":1,"place":{"page":'"$page"',"y":'"$y"'},"back":false,"forward":false,"search":'"$search"',"more":'"$more"',"active":'"$active"',"matches":"From engine","has_hits":'"$hits"',"show_matches":false,"review":false,"selection":'"$selection"',"buttons":[{"action":"share","title":"Share","enabled":'"$share"',"separator":false}],"can_cite":true,"quote":true,"field":"'"$field"'","submit":"'"$submit"'"}}' ;;
            *'"preview/close"'*) result='{"kind":"empty"}' ;;
            *'"preview/page"'*'"page":8'*|*'"page":8'*'"preview/page"'*)
              result='{"kind":"page","value":{"page":8,"width":612000,"height":792000,"rotation":0,"label":"xv","cite_label":"Cite","short":"xv","indicator":"Page xv of 9","description":"Page xv"}}' ;;
            *'"preview/page"'*)
              [ -e remembered ] || exit 5
              result='{"kind":"page","value":{"page":7,"width":612000,"height":792000,"rotation":0,"label":"xiv","cite_label":"Cite","short":"xiv","indicator":"Page xiv of 9","description":"Page xiv"}}' ;;
            *'"preview/highlights"'*)
              result='{"kind":"highlights","value":{"highlights":[]}}' ;;
            *'"preview/words"'*|*'"preview/outline"'*)
              result='{"kind":"empty"}' ;;
            *'"preview/keys"'*)
              result='{"kind":"keys","shortcuts":[{"id":"cite-page","key":{"key":"Return","modifiers":[]},"label":"Return","title":"Cite"},{"id":"open-preview","key":{"key":"Return","modifiers":["command"]},"label":"Command Return","title":"Open PDF"}]}' ;;
            *passages.pdf*)
              result='{"kind":"open","value":{"doc":3,"identity":"passages","handle_key":"passages","pages":9,"title":"Passages","anchor":{"place":{"page":7,"y":0},"revision":"spring"}}}' ;;
            *'"preview/select"'*)
              result='{"kind":"empty"}'
              share=true
              # A lost capture sends a text click at its starting point.
              coordinates() {
                for key in page x y; do
                  printf '%s' "$request" | sed -n 's/.*"'"$1"'":{[^}]*"'"$key"'":\([-0-9]*\).*/\1 /p'
                done
              }
              if [ "$(coordinates from)" = "$(coordinates to)" ]; then
                touch cleared
                selection=null
              else
              case "$request" in
                *'"mode":"word"'*) share=false; selection=null
                  result='{"kind":"failure","message":"No selected passage","no_pdf":false,"title":"Passages","retry":false}' ;;
                *'"mode":"line"'*) selection='{"id":40,"pages":"xiv","rects_by_page":[{"page":7,"rects":[]}],"text":"First tide"}' ;;
                *)
                  selection='{"id":41,"pages":"xiv","rects_by_page":[],"text":"Next tide"}'
                  if [ -e pending ]; then
                    send '{"jsonrpc":"2.0","method":"ibis/changed","params":{"kind":"preview","job":12,"reply":{"kind":"effect","relabeled":[],"value":{"kind":"file","name":"First.txt","path":"/invented/First.txt"}}}}'
                  fi ;;
              esac
              fi ;;
            *loose.pdf*)
              result='{"kind":"open","value":{"doc":2,"identity":"loose","handle_key":"loose","link_label":"Link","pages":9,"title":"loose.pdf","anchor":{"place":{"page":7,"y":0},"revision":"spring"}}}' ;;
            *'"preview/link"'*)
              result='{"kind":"linked","doc":2,"reference":{"library":"atlas","key":"tides"},"resume":true,"title":"Tides"}' ;;
            *'"preview/act"'*'"doc":3'*|*'"doc":3'*'"preview/act"'*)
              # Report the request without opening a share sheet or writing the clipboard.
              action=$(printf '%s' "$request" | sed -n 's/.*"action":"\([^"]*\)".*/\1/p')
              selected=$(printf '%s' "$request" | sed -n 's/.*"selection":\([0-9]*\).*/\1/p')
              printf '%s\n' "$request" >> actions
              case "$action $selected" in
                'clear-selection '*) touch cleared; selection=null; share=true; result='{"kind":"empty"}' ;;
                'share 40') touch pending; result='{"kind":"started","job":12}' ;;
                'cite 40') touch staged; result='{"kind":"started","job":13}' ;;
                *)
                  if [ "$action" = share ] && [ -z "$selected" ]; then
                    [ -e cleared ] || touch widened
                    selected=PDF
                  fi
                  result='{"kind":"failure","message":"'"$action $selected"'","no_pdf":false,"title":"Passages","retry":false}' ;;
              esac ;;
            *'"preview/act"'*)
              case "$request" in *'"page":7'*) ;; *) exit 7 ;; esac
              case "$request" in
                *'"action":"resume"'*) result='{"kind":"effect","relabeled":[],"value":{"kind":"added","next":"deliver"}}' ;;
                *'"doc":2'*) result='{"kind":"link","value":{"cancel_label":"Cancel","confirm_enabled":true,"confirm_label":"Link","count_label":"","create_enabled":true,"create_label":"Create","create_selected":true,"doc":2,"empty":"","query":"","rows":[],"search_label":"Find","title":"Link","turn":1}}' ;;
                *) case "$field" in
                xiv)
                  touch remembered
                  result='{"kind":"effect","relabeled":[{"page":7,"width":612000,"height":792000,"rotation":0,"label":"xiv","cite_label":"Cite","short":"xiv","indicator":"Page xiv of 9","description":"Page xiv"}],"value":{"kind":"added","next":"deliver"}}' ;;
                chap.) submit=resume; result='{"kind":"effect","relabeled":[],"value":{"kind":"page","problem":"Not a page number"}}' ;;
                *) exit 6 ;;
                esac ;;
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
        return fixture.scriptedClient(helper)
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
        try await eventually { reader.screen != nil && !reader.keys.isEmpty }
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
        let share = try XCTUnwrap(reader.commands.first { $0.action == .share })
        reader.setSelection(passage(.word))
        try await eventually { reader.status != nil }
        let reason = try XCTUnwrap(reader.status)
        XCTAssertTrue(reason.contains("selected passage"))
        reader.act(.open)
        try await eventually { reader.status != reason }
        XCTAssertFalse(reader.commands.contains { $0.action == .share && $0.enabled })
        reader.act(.share)
        XCTAssertNotEqual(reader.status, "share PDF")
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
        reader.run(try XCTUnwrap(reader.commands.first { $0.action == .share }))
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
        XCTAssertFalse(reader.commands.contains { $0.action == .copy && $0.enabled })
        reader.setSelection(passage())
        reader.cite()
        try await eventually(observed: reader.status) { reader.status == "cite 41" }
        let actions = try String(contentsOf: fixture.root.appendingPathComponent("actions"), encoding: .utf8)
        XCTAssertFalse(actions.contains(#""action":"share""#))
    }

    @MainActor
    func testReopeningClearsAndMatchUsesTheEngineSelection() async throws {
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
        try await eventually { reader.selection == nil }
        XCTAssertTrue(reader.selectionMarks.isEmpty)
        XCTAssertEqual(reader.marks[7]?.count, 1)
        reader.act(.share)
        try await eventually(observed: reader.status) { reader.status == "share PDF" }
        reader.find("ebb")
        try await eventually { !reader.matches.isEmpty }
        reader.setSelection(passage())
        try await eventually { reader.selection != nil }
        reader.chooseMatch(0)
        try await eventually { reader.currentMatch == 0 }
        XCTAssertEqual(reader.selection?.id, 41)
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
        XCTAssertFalse(actions.contains(#""pages""#))
        let fields = try String(contentsOf: fixture.root.appendingPathComponent("fields"), encoding: .utf8)
        XCTAssertTrue(fields.contains(#""text":"xvii""#))
    }

    @MainActor
    func testCommittedCitationStillRefreshesThePickerAfterClose() async throws {
        let fixture = try Fixture()
        var added = 0
        let reader = try await passageReader(fixture, connected: { true }, added: { added += 1 })
        reader.setSelection(passage(.line))
        reader.cite()
        try await eventually { FileManager.default.fileExists(atPath: fixture.root.appendingPathComponent("staged").path) }
        reader.close()
        try await eventually { added == 1 }
        XCTAssertNil(reader.document)
    }

    func testCancelledCitationNeverStartsOnTheBusyEngineQueue() async throws {
        let fixture = try Fixture()
        let client = try await previewClient(fixture)
        let doc = try await client.open(.init(target: .file(fixture.root.appendingPathComponent("passages.pdf")))).doc
        let screen = try await client.place(.show, in: doc)
        let held = Task { try await client.goTo("hold", in: doc) }
        try await eventually { FileManager.default.fileExists(atPath: fixture.root.appendingPathComponent("held").path) }
        let cite = Task.immediate { try await client.act(.cite, screen: screen, in: doc) }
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
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("Needs a window server") }
        let store = SceneDriver(engine: fixture.client(), file: fixture.library, writeCitation: { _ in 0 })
        let window = CitationWindow(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences())
        window.summon()
        try await eventually { store.settled && window.isVisible }
        let connected = store.previewConnection
        XCTAssertTrue(connected())
        window.summon()
        XCTAssertFalse(connected())
        // Over Word the picker steps aside until its reader has the new place.
        try await eventually { store.previewConnection() }
        window.dismiss()
        await store.dismissal?.value
    }

    @MainActor
    func testCopyAndCiteCommandsWaitForTheRead() async throws {
        let fixture = try Fixture()
        let reader = try await passageReader(fixture)
        let window = NSWindow()
        for action in [PreviewAction.copy, .copyWithCitation, .citeSelection] {
            reader.setSelection(passage())
            reader.act(action)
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
        reader.run(try XCTUnwrap(reader.commands.first { $0.action == .share }))
        reader.move(to: PreviewPlace(page: 8))
        try await eventually(observed: reader.status) { reader.status == "share 41" && reader.pages == "xv" }
        reader.cite()
        try await eventually(observed: reader.status) { reader.status == "cite 41" }
        reader.act(.citeSelection)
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
        let share = try XCTUnwrap(reader.commands.first { $0.action == .share })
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
        try await eventually { reader.searchFailure != nil }
        XCTAssertEqual(reader.searchFailure, "Invented page is offline")
        XCTAssertEqual(reader.matchLabel, "From engine")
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
        try await eventually { reader.current.page == 8 && reader.pages.isEmpty }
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

    func testWordCommandNeedsItsReport() {
        XCTAssertTrue(WordPane.confirmed(0, Data("Inserted the bibliography.\n".utf8)))
        XCTAssertFalse(WordPane.confirmed(0, Data()))
        XCTAssertFalse(WordPane.confirmed(0, Data([0xff])))
        XCTAssertFalse(WordPane.confirmed(1, Data("partial".utf8)))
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

    @MainActor
    func testWordReaderUsesTheOfferingProcessOnceAndCannotTurnARefusalIntoAnInsert() async throws {
        typealias Destination = AccessibilityWindow.WordDestination.Binding
        let prefix = ["word", "insert", "--with-app", "--offer-citation"]
        XCTAssertEqual(WordReader.arguments(Destination(path: "/Example.docx", title: "X")), prefix + ["--document", "/Example.docx"])
        XCTAssertEqual(WordReader.arguments(Destination(path: nil, title: "X")), prefix + ["--window-title", "X"])
        for offer in [#"{"unavailable":true}"#, "broken", "{}", #"{"style":"apa","citation":"Asked","undo":"change-id"}"#] {
            let running = WordReader.Running(process: Process())
            running.process.executableURL = URL(fileURLWithPath: "/bin/sh")
            running.process.arguments = ["-c", #"""
                printf '%s\n' "$1"
                [ "$(dd bs=1 count=2 2>/dev/null)" = BB ] || exit 1
                input=$(cat)
                case "$1:$input" in
                  '{}:'*'"change"'*) exit 1 ;;
                  '{}:'*'"references":[]'*) ;;
                  *'"citation":"Asked"'*':'*'"change":"Corrected"'*) ;;
                  *) exit 1 ;;
                esac
                case "$input" in *'"style":"apa"'*) echo '{"outcome":"written","edited":0}' ;; esac
                """#, "reader", offer]
            running.process.standardInput = running.request
            running.process.standardOutput = running.answer
            try running.process.run()
            let reader = WordReader(running: running)
            defer { reader.stop() }
            let result = await reader.offer()
            if offer.contains("unavailable") || offer == "broken" {
                guard case .unavailable = result else { return XCTFail("Expected refusal") }
                XCTAssertNil(reader.take())
                continue
            }
            guard case let .word(citation, style, undo) = result else { return XCTFail("Expected a Word offer") }
            XCTAssertEqual(style, offer == "{}" ? nil : "apa")
            XCTAssertEqual(citation, offer == "{}" ? nil : "Asked")
            XCTAssertEqual(undo, offer == "{}" ? nil : "change-id")
            reader.baseline()
            reader.baseline()
            let word = PickerWordCitation(change: citation.map { _ in "Corrected" }, references: [], style: style ?? "apa")
            let target = Destination(path: nil, title: "X", reader: reader)
            let answer = await Task.detached {
                WordPane.insert(word, destination: target, until: .now + .seconds(4))
            }.value
            XCTAssertEqual(answer, .written(edited: 0, stale: nil))
            XCTAssertNil(reader.take())
        }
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
        let opened = try await client.openWhenRead(fixture.opening)
        let north = try await client.find("north", in: opened.revision)
        try await client.confirmCopy(in: north)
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
        let client = fixture.client()
        let opened = try await client.openWhenRead(fixture.opening)
        let north = try await client.find("north", in: opened.revision)
        try await client.press("copy", in: north)
        let news = try await client.nextTask(in: opened.revision)
        guard case let .deliver(grant) = news.task else { return XCTFail("Expected a delivery") }
        XCTAssertEqual(grant.text, north.citation?.text)
        fixture.stop(signal: SIGKILL)
        let answer = PickerDone(id: news.id, outcome: .delivered(effect: .copied(reason: nil), word: nil))
        do {
            try await client.pickerInput(PickerDoneMethod.self, answer)
            XCTFail("The stopped process cannot acknowledge a copy")
        } catch {
            XCTAssertEqual(grant.action, .copy)
            XCTAssertEqual(grant.text, north.citation?.text)
        }
    }

    @MainActor
    func testClosedPeerAfterWritingLeavesTheCitationCopied() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let client = fixture.client()
        let opened = try await client.openWhenRead(fixture.opening)
        let north = try await client.find("north", in: opened.revision)
        try await client.pickerInput(PickerPressMethod.self, .init(clipboardGuard: nil, opening: opened.revision,
            scene: north.number, what: .front(copy: nil, pasteReady: true)))
        let ready = try await client.draw(in: opened.revision, after: north.number) { $0.main != nil }
        try await client.press(try XCTUnwrap(ready.main), in: ready)
        let news = try await client.nextTask(in: opened.revision)
        guard case let .deliver(grant) = news.task else { return XCTFail("Expected a delivery") }
        XCTAssertEqual(grant.action, .paste)
        let copied = grant.text
        fixture.stop(signal: SIGKILL)
        let effect = EngineClient.paste(42, on: ClosedLink()) { _, peer, isOpen in
            XCTAssertNil(peer)
            XCTAssertNil(isOpen)
            return .copied(reason: .pasteUnavailable)
        }
        XCTAssertEqual(effect, .copied(reason: .pasteUnavailable))
        XCTAssertEqual(copied, ready.citation?.text)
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
                                        presentation: nil, reload: nil, resume: nil, site: nil, summoned: false, vault: nil, writerToken: nil)
        let regular = try await picker.openWhenRead(opening)
        XCTAssertEqual(regular.libraries.map(\.kind), [], "Nothing is chosen for the person.")
        let practice = try await picker.openWhenRead(.init(app: nil, appRun: nil, choose: nil, editor: nil, file: nil,
            historyDocument: nil, identity: nil, language: .enUS, practice: .init(language: .enUS, output: "apa", words: nil),
            presentation: nil, reload: nil, resume: nil, site: nil, summoned: false, vault: nil, writerToken: nil))
        let search = try await picker.find("shannon", in: practice.revision)
        XCTAssertEqual(search.citation?.text, "(Shannon, 1948)")
        try await picker.press(try XCTUnwrap(search.main), in: search)
        let news = try await picker.nextTask(in: practice.revision)
        guard case let .practiceComplete(text, _) = news.task else { return XCTFail("Practice must stay in Ibis") }
        XCTAssertEqual(text, search.citation?.text)
        try await picker.pickerInput(PickerDoneMethod.self, .init(id: news.id, outcome: .done))
        let beforeChoice = try await settings.readSettings()
        XCTAssertTrue(beforeChoice.libraries.isEmpty)
        XCTAssertFalse(FileManager.default.fileExists(atPath: fixture.settings.path))

        let capture = PickerCapturePolicyRequest(app: "com.apple.TextEdit", identity: nil)
        // The next opening asks this first, on the connection practice used.
        _ = try await picker.requestPickerCapturePolicy(capture)
        let resuming = PickerOpenRequest(app: capture.app, appRun: nil, choose: nil, editor: nil, file: nil, historyDocument: nil, identity: nil, language: .enUS, practice: nil,
                                         presentation: nil, reload: nil, resume: true, site: nil, summoned: false, vault: nil, writerToken: nil)
        let empty = try await picker.openWhenRead(resuming)
        XCTAssertEqual(empty.libraries.map(\.kind), [], "Nothing is chosen for the person.")
        _ = try await settings.chooseLibrary(fixture.library)

        let reopenedPicker = fixture.client()
        let reopened = try await reopenedPicker.openWhenRead(opening)
        XCTAssertEqual(reopened.libraries.first?.condition, .ready)
        let real = try await reopenedPicker.find("north", in: reopened.revision)
        XCTAssertEqual(real.citation?.text, "(Vale, 2024)")
    }

    @MainActor
    func testSavedLibrarySurvivesNewClientAndRejectedReplacement() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let settings = fixture.client()
        let opening = PickerOpenRequest(app: nil, appRun: nil, choose: nil, editor: nil, file: nil, historyDocument: nil, identity: nil, language: .enUS, practice: nil,
                                        presentation: nil, reload: nil, resume: nil, site: nil, summoned: nil, vault: nil, writerToken: nil)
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
        let reply = try await picker.find("north", in: opened.revision)
        XCTAssertNotNil(reply.sections.first?.rows.first)
        XCTAssertNotNil(reply.citation?.text)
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
        try await picker.confirmCopy(in: reply)

        try FileManager.default.moveItem(at: fixture.library, to: missing)
        let moved = try await settings.readSettings()
        XCTAssertEqual(moved.libraries.first?.missing, true)
        // Ibis keeps no copy of the references, so the picker offers to find the file.
        let lostClient = fixture.client()
        let lost = try await lostClient.openWhenRead(opening)
        XCTAssertEqual(lost.libraries.first?.condition, .missing)
        let scene = try await lostClient.draw(in: lost.revision)
        XCTAssertNil(scene.main)
        XCTAssertFalse(scene.says.isEmpty)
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
        try (settingsFixture + #"""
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
            let client = fixture.scriptedClient(helper)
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
    func testSettingsConfirmsLostPreferenceReply() async throws {
        let fixture = try Fixture()
        let helper = fixture.root.appendingPathComponent("preferences-engine")
        let calls = fixture.root.appendingPathComponent("calls")
        try await writeSettingsReplies([
            "initial": [:],
            "saved": ["preferences": ["appearance": "dark", "density": "large", "text_size": "larger", "paste": false]],
        ], in: fixture)
        try (settingsFixture + #"""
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
        let preferences = SettingsModel(engine: fixture.scriptedClient(helper)) { _ in applied += 1 }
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

        preferences.apply(.resetAll)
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
        try (settingsFixture + #"""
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
            let client = fixture.scriptedClient(helper)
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
        func remember(_ id: String, over request: PickerOpenRequest) async throws -> PickerScene {
            let opened = try await client.openWhenRead(request)
            let first = try await client.find("north", in: opened.revision)
            try await client.press(try XCTUnwrap(first.formatButton), in: first)
            let menu = try await client.draw(in: opened.revision, after: first.number) { $0.panel != nil }
            let key = "style-" + id
            XCTAssertTrue(menu.buttons.contains { $0.id == key })
            try await client.press(key, in: menu)
            let changed = try await client.draw(in: opened.revision, after: menu.number) { $0.panel == nil }
            try await client.press(try XCTUnwrap(changed.formatButton), in: changed)
            let again = try await client.draw(in: opened.revision, after: changed.number) { $0.panel != nil }
            XCTAssertTrue(again.buttons.contains { $0.id == "remember" })
            try await client.press("remember", in: again)
            return again
        }
        _ = try await remember("modern-language-association", over: text)
        let stored = try await client.openWhenRead(text).formatScope
        XCTAssertEqual(stored.format, "modern-language-association")
        XCTAssertEqual(stored.from, .app)
        XCTAssertEqual(stored.rememberedFor, text.app)

        func browser(_ site: String) -> PickerOpenRequest {
            PickerOpenRequest(app: "com.apple.Safari", appRun: nil, choose: nil, editor: nil, file: fixture.library.path, historyDocument: nil, identity: nil, language: .enUS, practice: nil,
                              presentation: nil, reload: nil, resume: nil, site: site, summoned: nil, vault: nil, writerToken: nil)
        }
        let overleaf = browser("overleaf.com")
        let googleDocs = browser("docs.google.com")
        let latex = try await client.openWhenRead(overleaf).formatScope
        XCTAssertEqual(latex.remembersFor, "overleaf.com")
        XCTAssertNil(latex.rememberedFor)
        let siteMenu = try await remember("pandoc", over: overleaf)
        let savedSite = try await client.openWhenRead(overleaf).formatScope
        XCTAssertEqual(savedSite.rememberedFor, "overleaf.com")
        let docs = try await client.openWhenRead(googleDocs).formatScope
        XCTAssertEqual(docs.format, "apa")
        XCTAssertNil(docs.rememberedFor)
        try await client.press("remember", in: siteMenu)
        let unchanged = try await client.openWhenRead(googleDocs)
        XCTAssertEqual(unchanged.formatScope, docs)
        let unknown = try await client.openWhenRead(browser("unlisted.invalid")).formatScope
        XCTAssertEqual(unknown.remembersFor, "com.apple.Safari")
        let otherClient = fixture.client()
        let reopened = try await otherClient.openWhenRead(overleaf).formatScope
        XCTAssertEqual(reopened, savedSite)
        let originalApp = try await otherClient.openWhenRead(text).formatScope
        XCTAssertEqual(originalApp, stored)
        let original = try await otherClient.openWhenRead(text)
        let search = try await otherClient.find("north", in: original.revision)
        _ = try await remember("apa", over: text)
        try await otherClient.press("copy", in: search)
        // draw treats any grant here as a failure.
        _ = try await otherClient.draw(in: original.revision, after: search.number) { !$0.says.isEmpty }
        let refreshed = try await client.openWhenRead(text)
        XCTAssertEqual(refreshed.formatScope.format, "apa")
    }

    @MainActor
    func testGuardedDeliveryConsumesPreviewAndObservesRevocation() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let client = fixture.client()
        let opened = try await client.openWhenRead(fixture.opening)
        XCTAssertTrue(opened.libraries.first?.condition == .ready)
        XCTAssertTrue(opened.pasteEnabled)
        let initial = try await client.draw(in: opened.revision) { !$0.searching && !$0.sections.isEmpty }
        XCTAssertEqual(initial.sections.first?.kind, .recentlyAdded)
        XCTAssertNil(initial.marked)
        let search = try await client.find("north, p. 12", in: opened.revision)
        let row = try XCTUnwrap(search.sections.first?.rows.first)
        XCTAssertEqual(row.title, "Invented lanterns of North Quay")
        XCTAssertEqual(row.authors, ["Mira Vale"])
        XCTAssertEqual(row.year, "2024")
        XCTAssertEqual(row.journal, "Journal of Imaginary Cities")
        try await client.press("add", in: search)
        let edited = try await client.draw(in: opened.revision, after: search.number) { $0.main != nil && $0.citation?.references.first?.added == true }
        XCTAssertEqual(edited.citation?.references.first?.details.locator?.value, "12")
        let browse = try await client.find("bridges", in: opened.revision, number: 2)
        XCTAssertNotEqual(browse.sections.first?.rows.first?.id, row.id)
        let browsed = try await client.find("", in: opened.revision, number: 3)
        XCTAssertEqual(browsed.citation?.references.map(\.item), [row.id])
        XCTAssertEqual(browsed.citation?.text, edited.citation?.text)

        let preferences = fixture.client()
        let disabled = try await preferences.setPreference(.paste, .boolean(false))
        XCTAssertFalse(disabled.preferences.paste)

        try await client.confirmCopy(in: browsed)
        let sent = try await client.draw(in: opened.revision, after: browsed.number) { $0.citation == nil }
        try await client.press("copy", in: browsed)
        let spent = try await client.draw(in: opened.revision, after: sent.number)
        XCTAssertNil(spent.main)
        let copyOnly = try await client.openWhenRead(fixture.opening)
        XCTAssertFalse(copyOnly.pasteEnabled)
        let copyPreview = try await client.find("north", in: copyOnly.revision)
        let enabled = try await preferences.setPreference(.paste, .boolean(true))
        XCTAssertTrue(enabled.preferences.paste)
        try await client.press(try XCTUnwrap(copyPreview.main), in: copyPreview)
        let news = try await client.nextTask(in: copyOnly.revision)
        guard case let .deliver(grant) = news.task else { return XCTFail("Expected a delivery") }
        XCTAssertEqual(grant.action, .copy, "A new preference must not enable paste for an old opening.")
        try await client.pickerInput(PickerDoneMethod.self, .init(id: news.id, outcome: .delivered(effect: .copied(reason: nil), word: nil)))
        let reopened = try await client.openWhenRead(fixture.opening)
        XCTAssertTrue(reopened.pasteEnabled)
    }

    @MainActor
    func testReadReconnectsAfterCrashAndNewerBuildWins() async throws {
        let fixture = try Fixture()
        let original = try fixture.identifyDaemon()
        let client = fixture.client()
        let first = try await client.openWhenRead(fixture.opening)
        let before = try await client.find("north", in: first.revision)
        try await client.press("add", in: before)
        fixture.stop(signal: SIGKILL)
        do {
            try await client.press("copy", in: before)
            XCTFail("A press replayed into a new session.")
        } catch { }
        let reopened = try await client.openWhenRead(fixture.opening)
        let recovered = try await client.find("north", in: reopened.revision)
        XCTAssertEqual(recovered.sections, before.sections)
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
        let next = try await upgraded.openWhenRead(fixture.opening)
        let upgradedRows = try await upgraded.find("north", in: next.revision)
        XCTAssertEqual(upgradedRows.sections, before.sections)
        let replacement = try fixture.identifyDaemon(binary: newerBinary)
        XCTAssertNotEqual(replacement, restarted)

        // The older app must not start a second engine beside a newer one.
        do {
            _ = try await client.openWhenRead(fixture.opening)
            XCTFail("The older app must refuse the newer engine.")
        } catch { }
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

private let settingsFixture = #"""
#!/bin/sh
export LC_ALL=C
cd "$(dirname "$0")" || exit 1
send_reply() {
  printf 'Content-Length: %s\r\n\r\n%s' "${#reply}" "$reply"
}
read_request() {
  while IFS= read -r header && IFS= read -r separator; do
    count=$(printf '%s' "$header" | tr -dc '0-9')
    request=$(dd bs=1 count="$count" 2>/dev/null)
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

extension EngineProcess: EngineSession {
    public func request(_ body: Data) throws -> Data {
        deadline = .now + .seconds(10)
        try send(body)
        return try receive()
    }
}

private extension Fixture {
    func scriptedClient(_ helper: URL) -> EngineClient {
        EngineClient(binary: helper, configuration: configuration, openSession: { binary, configuration, changed in
            try EngineProcess(binary: binary, configuration: configuration, arguments: [], changed: changed)
        })
    }
}
