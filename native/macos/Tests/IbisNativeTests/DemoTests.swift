import AppKit
import XCTest
@testable import IbisNative

final class DemoTests: XCTestCase {
    func testCitationsJoinTheTextAsTypingWould() {
        XCTAssertEqual(DemoDocument.separator(after: "", entry: false), "")
        XCTAssertEqual(DemoDocument.separator(after: "answers", entry: false), " ")
        XCTAssertEqual(DemoDocument.separator(after: "end.", entry: false), " ")
        XCTAssertEqual(DemoDocument.separator(after: "answers~", entry: false), "")
        XCTAssertEqual(DemoDocument.separator(after: "(", entry: false), "")
        XCTAssertEqual(DemoDocument.separator(after: "word ", entry: false), "")
        XCTAssertEqual(DemoDocument.separator(after: "line\n", entry: false), "")
    }

    func testAnEntryStartsAParagraph() {
        XCTAssertEqual(DemoDocument.separator(after: "", entry: true), "")
        XCTAssertEqual(DemoDocument.separator(after: "(Turing, 1950)", entry: true), "\n\n")
        XCTAssertEqual(DemoDocument.separator(after: "\n", entry: true), "")
    }

    /// The shell lays out what the engine declares: every document tab pastes somewhere and has a format.
    func testTheEngineDeclaresEachTabAndStep() {
        let demo = SettingsDeclaration.onboarding.demo
        XCTAssertEqual(demo.tabs.map(\.id), [.latex, .markdown, .word, .check, .share, .ai])
        for tab in demo.tabs where tab.text != nil {
            XCTAssertNotNil(tab.app, "\(tab.id)")
            XCTAssertNotNil(tab.format, "\(tab.id)")
        }
        XCTAssertEqual(Set(demo.steps.map(\.id)).count, 7)
    }

    @MainActor
    func testPresentingRepeatedlyCitesChecksPacksAndResets() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        let passes = ProcessInfo.processInfo.environment["IBIS_DEMO_STRESS_PASSES"].flatMap(Int.init) ?? 2
        let session = try XCTUnwrap(DemoSession.start(binary: fixture.binary))
        let controller = DemoWindow(session: session, shortcut: { nil }, replace: { _, _ in }, ended: {})
        controller.showWindow(nil)
        defer { controller.close() }
        let check = try XCTUnwrap(session.document.tabs.first { $0.id == .check })
        let share = try XCTUnwrap(session.document.tabs.first { $0.id == .share })

        for pass in 0..<passes {
            session.document.presenting = true
            for tab in session.document.tabs where tab.app != nil {
                session.document.selected = tab.id
                session.document.scale = pass.isMultiple(of: 2) ? .presentation : .double
                let editor = session.document.editor(for: tab)
                let text = try XCTUnwrap(editor.documentView as? NSTextView)
                let before = text.string
                try await eventually {
                    editor.magnification == session.document.scale.multiplier
                        && abs(text.frame.width - editor.contentView.bounds.width) < 1
                }
                controller.summon()
                let store = session.store
                try await eventually { store.libraryReady && store.settled }
                store.type("zzqxv")
                store.type("turing")
                try await eventually {
                    store.settled && store.rows.contains { $0.title.localizedCaseInsensitiveContains("Computing Machinery") }
                }
                store.deliver()
                try await eventually { !store.isDelivering && text.string != before }
                XCTAssertTrue(text.string.hasPrefix(before))
            }
            session.document.selected = .check
            let checked = try await session.runScene(check)
            guard case let .report(report) = checked.result else { return XCTFail(checked.status) }
            XCTAssertTrue(report.findings.contains { $0.text.contains("demo-missing-") })
            session.document.selected = .share
            let packed = try await session.runScene(share)
            guard case let .report(pack) = packed.result else { return XCTFail(packed.status) }
            XCTAssertTrue(pack.files.contains("Reading list.md"))
            XCTAssertTrue(pack.files.contains("References.bib"))
            session.reset()
            XCTAssertEqual(session.document.selected, .latex)
            XCTAssertTrue(session.tour.done.isEmpty && session.sceneResults.isEmpty)
        }
    }

    /// After the Demo opens its essay, only the essay is the Demo's: any other Word document keeps the person's library.
    func testOnlyTheEssayInWordAnswersTheDemo() {
        let essay = URL(fileURLWithPath: "/tmp/ibis-demo-x/Ibis Demo Essay.docx")
        XCTAssertTrue(DemoSession.showsEssay(document: essay, title: nil, essay: essay))
        XCTAssertFalse(DemoSession.showsEssay(document: URL(fileURLWithPath: "/Users/someone/Thesis.docx"),
                                              title: "Ibis Demo Essay.docx", essay: essay))
        XCTAssertTrue(DemoSession.showsEssay(document: nil, title: "Ibis Demo Essay", essay: essay))
        XCTAssertTrue(DemoSession.showsEssay(document: nil, title: "Ibis Demo Essay.docx [Compatibility Mode]", essay: essay))
        XCTAssertFalse(DemoSession.showsEssay(document: nil, title: "Ibis Demo Essay 2", essay: essay))
        XCTAssertFalse(DemoSession.showsEssay(document: nil, title: "Thesis", essay: essay))
        XCTAssertFalse(DemoSession.showsEssay(document: nil, title: nil, essay: essay))
    }

    /// The talk runs opening slide, each scene live with any drawn slide that leads into it,
    /// the closing drawn slides, the closing slide, and back, one step at a time.
    @MainActor
    func testPresentModeStepsThroughSlidesAndScenes() throws {
        let document = DemoDocument()
        let demo = SettingsDeclaration.onboarding.demo
        document.startPresenting()
        XCTAssertEqual(document.stop, .slide(.intro))
        XCTAssertFalse(document.canGoBack)
        var visited = [document.stop]
        while document.canGoForward {
            document.forward()
            visited.append(document.stop)
        }
        XCTAssertEqual(visited, document.stops)
        XCTAssertEqual(visited.filter { if case .live = $0 { true } else { false } },
                       (demo.talk + demo.extras).map(DemoStop.live))
        XCTAssertEqual(visited[1], .live(demo.talk[0]), "The talk opens on a sentence finished live")
        XCTAssertEqual(visited[2], .slide(.explainer(0)), "then how it worked")
        let outro = try XCTUnwrap(visited.firstIndex(of: .slide(.outro)))
        XCTAssertEqual(visited.count - outro - 1, demo.extras.count + 1, "the extras, after the close")
        while document.canGoBack { document.back() }
        XCTAssertEqual(document.stop, .slide(.intro))
    }

    /// While presenting, the window takes the talk's keys before the editor does.
    @MainActor
    func testPresentingKeysMoveTheTalkEvenFromTheEditor() throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        let session = try XCTUnwrap(DemoSession.start(binary: fixture.binary))
        let controller = DemoWindow(session: session, shortcut: { nil }, replace: { _, _ in }, ended: {})
        defer { controller.close() }
        let window = try XCTUnwrap(controller.window)
        controller.showWindow(nil)
        let document = session.document
        document.startPresenting()
        let stops = document.stops
        let live = try XCTUnwrap(stops.firstIndex(of: .live(.latex)))
        document.go(stops[live])
        let tab = try XCTUnwrap(document.selectedTab)
        window.makeFirstResponder(document.editor(for: tab).documentView)
        func press(_ code: UInt16, _ characters: String) {
            let event = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0,
                                         windowNumber: window.windowNumber, context: nil, characters: characters,
                                         charactersIgnoringModifiers: characters, isARepeat: false, keyCode: code)
            window.sendEvent(try! XCTUnwrap(event))
        }
        let before = document.source(for: tab)
        press(124, "\u{F703}")
        XCTAssertEqual(document.stop, stops[live + 1])
        press(123, "\u{F702}")
        XCTAssertEqual(document.stop, .live(.latex))
        press(49, " ")
        XCTAssertEqual(document.stop, stops[live + 1])
        XCTAssertEqual(document.source(for: tab), before, "Space moved the talk instead of typing")
        press(53, "\u{1B}")
        XCTAssertFalse(document.presenting)
        let ended = document.stop
        press(124, "\u{F703}")
        XCTAssertEqual(document.stop, ended, "Arrows belong to the text again once the talk ends")
    }

    /// Word shows the file name in its title bar, so it reads as the Demo's essay.
    @MainActor
    func testTheWordEssayHasAReadableName() {
        let first = DemoSession.wordDocumentName()
        let next = DemoSession.wordDocumentName()
        let base = "\(SettingsDeclaration.text(SettingsDeclaration.onboarding.demo.title)) \(SettingsDeclaration.text("demo-tab-word"))"
        for name in [first, next] {
            XCTAssertTrue(name.hasPrefix(base) && name.hasSuffix(".docx"), name)
            XCTAssertNil(name.range(of: "[0-9A-F]{6}", options: .regularExpression), name)
        }
        XCTAssertNotEqual(first, next)
    }

    /// The pack and the check name the works their drafts cite, from the library, before any run.
    @MainActor
    func testScenesNameTheWorksTheirDraftsCite() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        let session = try XCTUnwrap(DemoSession.start(binary: fixture.binary))
        defer { session.end() }
        let share = try XCTUnwrap(session.document.tabs.first { $0.id == .share })
        await session.readCitations(share)
        let citations = try XCTUnwrap(session.sceneCitations[.share])
        let draft = try XCTUnwrap(session.manuscript(share))
        XCTAssertFalse(citations.isEmpty)
        for key in citations.flatMap(DemoSceneView.keys) { XCTAssertTrue(draft.contains(key), key) }
        let works = citations.flatMap { $0.works ?? [] }
        XCTAssertEqual(works.count, 3, "\(works)")
        XCTAssertTrue(works.contains { $0.contains("Computing Machinery") }, "\(works)")

        let check = try XCTUnwrap(session.document.tabs.first { $0.id == .check })
        await session.readCitations(check)
        let checked = try XCTUnwrap(session.sceneCitations[.check])
        XCTAssertEqual(checked.count, 2)
        XCTAssertEqual(checked.filter { ($0.works ?? []).isEmpty }.count, 1, "the missing reference names no work")
    }

    @MainActor
    func testPresentationEditorOnlyShowsTheScrollerForOverflow() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        let session = try XCTUnwrap(DemoSession.start(binary: fixture.binary))
        let controller = DemoWindow(session: session, shortcut: { nil }, replace: { _, _ in }, ended: {})
        controller.showWindow(nil)
        defer { controller.close() }
        // Presenting fills the screen. A fixed laptop-sized frame keeps the result the same on
        // any machine, including a CI runner with a small screen.
        controller.window?.setFrame(NSRect(x: 0, y: 0, width: 1512, height: 945), display: true)
        session.document.presenting = true
        session.document.scale = .presentation

        let tab = try XCTUnwrap(session.document.selectedTab)
        let editor = session.document.editor(for: tab)
        let text = try XCTUnwrap(editor.documentView as? NSTextView)
        let scroller = try XCTUnwrap(editor.verticalScroller)
        try await eventually { editor.magnification == 1.5 && scroller.isHidden }

        let lines = String(repeating: "\nAn extra line in the demonstration manuscript.", count: 25)
        text.insertText(lines, replacementRange: text.selectedRange())
        try await eventually { !scroller.isHidden && editor.contentView.documentRect.height > editor.contentView.bounds.height }
        text.scrollRangeToVisible(NSRange(location: text.string.utf16.count, length: 0))
        XCTAssertGreaterThan(editor.contentView.bounds.origin.y, 0)

        session.document.scale = .double
        try await eventually { editor.magnification == 2 && !scroller.isHidden }
        // Reset at the scale the draft was shown to fit at: whether it fits at
        // double size depends on the screen.
        session.document.scale = .presentation
        session.document.reset(tab)
        // Back at the top; the clip may sit a fraction of a point off a pixel edge.
        try await eventually(observed: "hidden \(scroller.isHidden), top \(editor.contentView.bounds.origin.y)") {
            editor.magnification == 1.5 && scroller.isHidden && abs(editor.contentView.bounds.origin.y) < 0.5
        }
    }

    @MainActor
    func testPresenterNotesOpenInTheirOwnWindowAndCloseWithTheDemo() throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        let session = try XCTUnwrap(DemoSession.start(binary: fixture.binary))
        let controller = DemoWindow(session: session, shortcut: { nil }, replace: { _, _ in }, ended: {})
        controller.showWindow(nil)
        defer { controller.close() }
        session.document.presenting = true

        controller.toggleNotes()
        let title = SettingsDeclaration.text(SettingsDeclaration.onboarding.demo.presenterNotes)
        let notes = try XCTUnwrap(NSApp.windows.first { $0.title == title && $0.isVisible })
        XCTAssertNil(notes.parent)
        XCTAssertNotEqual(notes.windowNumber, controller.window?.windowNumber)

        controller.toggleNotes()
        XCTAssertFalse(notes.isVisible)
        controller.toggleNotes()
        XCTAssertTrue(notes.isVisible)
        controller.close()
        XCTAssertFalse(notes.isVisible)
    }

    @MainActor
    func testAnImportedDemoKeepsTheOriginalAndOtherDemoOpen() async throws {
        let fixture = try Fixture()
        let first = try XCTUnwrap(DemoSession.start(binary: fixture.binary))
        defer { first.end() }
        let bib = fixture.root.appendingPathComponent("Invented Demo.bib")
        let original = Data("@book{vale2024, title={An Invented Reading List}, author={Vale, Mira}, year={2024}}\n".utf8)
        try original.write(to: bib)
        let imported = await DemoSession.importing(binary: fixture.binary, source: bib)
        let second = try XCTUnwrap(imported)
        defer { second.end() }
        XCTAssertFalse(second.usesSamples)
        let firstCheck = try XCTUnwrap(first.document.tabs.first { $0.id == .check })
        let secondCheck = try XCTUnwrap(second.document.tabs.first { $0.id == .check })
        XCTAssertTrue(first.manuscript(firstCheck)?.contains("shannon1948") == true)
        XCTAssertTrue(second.manuscript(secondCheck)?.contains("vale2024") == true)
        XCTAssertEqual(try Data(contentsOf: bib), original)
    }

    @MainActor
    func testReplayKeepsTheOtherSceneAndPresentationScale() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        let session = try XCTUnwrap(DemoSession.start(binary: fixture.binary))
        defer { session.end() }
        let check = try XCTUnwrap(session.document.tabs.first { $0.id == .check })
        let share = try XCTUnwrap(session.document.tabs.first { $0.id == .share })
        _ = try await session.runScene(check)
        let pack = try await session.runScene(share)
        session.document.selected = .check
        session.document.presenting = true
        session.document.scale = .double
        await session.replayScene()
        XCTAssertNil(session.sceneResults[.check])
        XCTAssertEqual(session.sceneResults[.share], pack)
        XCTAssertEqual(session.document.selected, .check)
        XCTAssertEqual(session.document.scale, .double)
        XCTAssertTrue(session.document.presenting)
    }

    @MainActor
    func testLiveDemoInsertsAnEditableCitationInInstalledWord() async throws {
        guard ProcessInfo.processInfo.environment["IBIS_TEST_LIVE_WORD"] == "1",
              CGSessionCopyCurrentDictionary() != nil else {
            throw XCTSkip("Opt in on a Mac with Microsoft Word and a free desktop.")
        }
        _ = NSApplication.shared
        let fixture = try Fixture()
        let session = try XCTUnwrap(DemoSession.start(binary: fixture.binary))
        let controller = DemoWindow(session: session, shortcut: { nil }, replace: { _, _ in }, ended: {})
        controller.showWindow(nil)
        defer { if controller.window?.isVisible == true { controller.close() } }
        session.document.selected = .word
        let tab = try XCTUnwrap(session.document.selectedTab)
        await session.openExternal(tab)
        try await eventually { session.foregroundWord != nil }
        let document = session.wordDocument
        let before = try await liveWord(document, """
            set r to text object of paragraph 1 of d
            set p to (end of content of r) - 1
            select (create range d start p end p)
            return content of r
            """)
        XCTAssertTrue(controller.answersShortcut)
        controller.togglePicker()
        let store = session.store
        try await eventually { store.libraryReady && store.settled }
        store.type("kahneman, 263")
        try await eventually {
            store.settled && store.rows.contains { $0.title.localizedCaseInsensitiveContains("Prospect Theory") }
        }
        var receipt: (DeliveryEffect, String)?
        store.didReceiveDelivery = { text, effect, _ in receipt = (effect, text) }
        XCTAssertEqual(store.screen?.deliveryPlan.action, .paste)
        store.deliver()
        try await eventually { !store.isDelivering && !session.pickerIsOpen }
        let delivery = try XCTUnwrap(receipt)
        XCTAssertEqual(delivery.0, .wordInserted, delivery.1)
        guard delivery.0 == .wordInserted else { return }
        let after = try await liveWord(document, """
            if (count of fields of d) is not 1 then error number -1728
            set f to field 1 of d
            return (content of field code of f) & linefeed & (content of result range of f)
            """)
        XCTAssertTrue(before.contains("Decisions under risk"))
        XCTAssertTrue(after.contains("CSL_CITATION"))
        XCTAssertTrue(after.contains("Kahneman") && after.contains("263"))
        await session.replayScene()
        XCTAssertFalse(FileManager.default.fileExists(atPath: document.path))
        await session.openExternal(tab)
        try await eventually { session.foregroundWord != nil }
        let fields = try await liveWord(document, "return count of fields of d")
        XCTAssertEqual(fields.trimmingCharacters(in: .whitespacesAndNewlines), "0")
        controller.close()
        try await eventually { !FileManager.default.fileExists(atPath: document.path) }
    }

    private func liveWord(_ document: URL, _ commands: String) async throws -> String {
        try await Task.detached {
            let script = """
                on run argv
                  set expectedPath to item 1 of argv
                  set expectedAlias to ((POSIX file expectedPath) as alias) as text
                  tell application "Microsoft Word"
                    set d to active document
                    set observedPath to full name of d
                    if observedPath is not expectedPath and observedPath is not expectedAlias then error number -1728
                    \(commands)
                  end tell
                end run
                """
            let process = Process()
            let output = Pipe()
            process.executableURL = URL(fileURLWithPath: "/usr/bin/osascript")
            process.arguments = ["-e", script, document.path]
            process.standardOutput = output
            try process.run()
            let result = output.fileHandleForReading.readDataToEndOfFile()
            process.waitUntilExit()
            guard process.terminationStatus == 0 else { throw CocoaError(.fileReadUnknown) }
            return String(decoding: result, as: UTF8.self)
        }.value
    }
}
