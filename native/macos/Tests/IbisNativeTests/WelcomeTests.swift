import AppKit
import Carbon
import XCTest
@testable import IbisNative

final class WelcomeTests: XCTestCase {
    @MainActor
    func testReadyExplainsThePasteChoiceBeforeRequestingAccess() throws {
        let rows = SettingsDeclaration.onboarding.ready
        let toggle = try XCTUnwrap(rows.first { $0.id == .paste })
        XCTAssertEqual(toggle.helpLine, "welcome-paste-permission")
        XCTAssertFalse(rows.contains { $0.id == .pasteAccess })

        func hint(firstRun: Bool = true, asked: Bool = false, enabled: Bool = true,
                  granted: Bool = false, limited: Bool = false) -> String {
            SettingsRowView.pasteHelp(toggle, firstRun: firstRun, asked: asked, enabled: enabled,
                                      granted: granted, limited: limited)
        }
        XCTAssertEqual(hint(), SettingsDeclaration.text(toggle.helpLine))
        XCTAssertEqual(hint(enabled: false), PickerWords.text(.pickerNativePasteCopyMode))
        XCTAssertEqual(hint(enabled: false, granted: true), PickerWords.text(.pickerNativePasteCopyMode))
        XCTAssertEqual(hint(granted: true), PickerWords.text(.pickerNativeSettingsPasteReady))
        XCTAssertEqual(hint(asked: true, limited: true), PickerWords.text(.pickerNativeSettingsPasteLimited))
        XCTAssertTrue(hint(limited: true).contains(PickerWords.text(.pickerNativeSettingsPasteLimited)))
        XCTAssertTrue(hint(limited: true).contains(SettingsDeclaration.text(toggle.helpLine)))
        XCTAssertEqual(hint(asked: true), PickerWords.text(.pickerNativeSettingsPasteAccessNeeded))
        XCTAssertEqual(hint(firstRun: false), PickerWords.text(.pickerNativeSettingsPasteAccessNeeded))
    }

    @MainActor
    func testOnlyFinishingVisibleFirstRunWithPasteOnCanRequestAccess() {
        XCTAssertTrue(WelcomeWindow.shouldOfferPaste(firstRun: true, visible: true, finished: true, enabled: true))
        XCTAssertFalse(WelcomeWindow.shouldOfferPaste(firstRun: false, visible: true, finished: true, enabled: true))
        XCTAssertFalse(WelcomeWindow.shouldOfferPaste(firstRun: true, visible: false, finished: true, enabled: true))
        XCTAssertFalse(WelcomeWindow.shouldOfferPaste(firstRun: true, visible: true, finished: false, enabled: true))
        XCTAssertFalse(WelcomeWindow.shouldOfferPaste(firstRun: true, visible: true, finished: true, enabled: false))
    }

    @MainActor
    func testWelcomePracticeCompletesInsideIbis() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = SceneDriver(engine: fixture.client(), file: fixture.library, writeCitation: { _ in
            XCTFail("Welcome practice cannot write to the clipboard")
            return 0
        })

        let setup = WelcomeSetup(engine: fixture.client())
        setup.start(firstRun: true)
        setup.send(.choose(place: .word))
        await setup.settle()
        var progress: [PracticeProgress] = []
        store.practiceProgress = { progress.append($0); setup.record($0) }
        store.practiceCompleted = {
            setup.land($0, $1)
            return true
        }
        store.open(app: nil, name: nil, practice: .init(language: .enUS, output: setup.output, words: setup.practiceWords))
        try await eventually { store.settled && store.practiceDestination != nil }
        XCTAssertEqual(progress, [.opened])
        store.type("")
        try await eventually { store.settled }
        XCTAssertFalse(progress.contains(.typed))
        XCTAssertFalse(setup.landed)
        store.type("shannon")
        try await eventually { store.settled && store.scene?.main != nil }
        await setup.settle()
        let scene = try XCTUnwrap(store.scene)
        let text = try XCTUnwrap(scene.citation?.text)
        store.press(.button(id: try XCTUnwrap(scene.main), on: nil), on: scene)
        try await eventually { progress.last == .submitted }
        await setup.settle()
        XCTAssertEqual(setup.cited.first?.text, text)
        XCTAssertEqual(progress.suffix(2), [.typed, .submitted])
    }

    @MainActor
    func testTheIntroductionGoesOnBackAndSkips() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let setup = WelcomeSetup(engine: fixture.client())
        setup.start(firstRun: true)
        await setup.settle()
        XCTAssertTrue(setup.opening)
        XCTAssertEqual(setup.sceneTime, WelcomeStage.end)
        XCTAssertEqual(setup.state?.question, true)
        XCTAssertTrue(setup.cited.isEmpty)
        XCTAssertFalse(setup.practising)
        setup.send(.choose(place: .latex))
        setup.record(.opened)
        await setup.settle()
        XCTAssertEqual(setup.step, .cite)
        XCTAssertEqual(setup.instruction?.event, .typed)
        setup.returnToPage()
        await setup.settle()
        XCTAssertEqual(setup.instruction?.event, .opened)
        setup.record(.opened)
        setup.land("\\cite{shannon1948}", [])
        setup.send(.next)
        setup.send(.skip)
        await setup.settle()
        XCTAssertEqual(setup.step, .library)
        XCTAssertEqual(setup.state?.practiced, false)
        setup.send(.next)
        setup.send(.back)
        setup.send(.back)
        await setup.settle()
        XCTAssertEqual(setup.step, .page, "Back returns to where Skip was pressed")
        setup.send(.back)
        await setup.settle()
        XCTAssertTrue(setup.landed, "The page keeps what was cited")
        setup.send(.back)
        await setup.settle()
        XCTAssertTrue(setup.opening)
        XCTAssertEqual(setup.sceneTime, WelcomeStage.end)
        XCTAssertEqual(setup.place?.id, .latex)
        setup.reset()
        await setup.settle()
        XCTAssertNil(setup.place)
        XCTAssertTrue(setup.cited.isEmpty)
        XCTAssertEqual(setup.firstTime, false, "Done without a library still finishes this introduction")
    }

    @MainActor
    func testOpeningResumesAndSampleFitsAboveTheDock() throws {
        let fixture = try Fixture()
        let setup = WelcomeSetup(engine: fixture.client())
        setup.sceneTime = 5
        setup.play()
        setup.pause()
        XCTAssertGreaterThanOrEqual(try XCTUnwrap(setup.sceneTime), 5)
        for size in [MacLayout.welcomeSize, CGSize(width: 760, height: 540)] {
            // A translated title can add a line to the dock.
            for height in [CGFloat(70), 92] {
                let page = WelcomeStage.sampleFrame(in: size, dockHeight: height)
                XCTAssertTrue(CGRect(origin: .zero, size: size).contains(page))
                XCTAssertEqual(page.midX, size.width / 2)
                XCTAssertGreaterThanOrEqual(page.width, 480)
                XCTAssertGreaterThan(page.minY, 150)
                XCTAssertLessThan(page.maxY, size.height - WelcomeLayout.barBottom - height)
            }
        }
    }

    @MainActor
    private func practice(_ picker: EngineClient, _ output: String?, words: String = "shannon") async throws
        -> (completed: String?, cited: [CitationItem]) {
        let sample = PickerPracticeOpenRequest(language: PickerWords.language, output: output, words: words)
        let request = PickerOpenRequest(app: nil, appRun: nil, choose: nil, editor: nil, file: nil, historyDocument: nil,
            identity: nil, language: sample.language, practice: sample, presentation: nil, reload: nil, resume: nil,
            site: nil, summoned: nil, vault: nil, writerToken: nil)
        let opened = try await picker.open(request)
        let scene = try await picker.find(words, in: opened.revision)
        try await picker.press(try XCTUnwrap(scene.main), in: scene)
        let task = try await picker.nextTask(in: opened.revision)
        guard case let .practiceComplete(text, items) = task.task else { throw LinkError.changed }
        let refs = try XCTUnwrap(scene.citation?.references)
        XCTAssertEqual(items.map(\.item), refs.map(\.item))
        try await picker.pickerInput(PickerDoneMethod.self, .init(id: task.id, outcome: .done))
        return (text, items)
    }

    /// Another place shows the same citations its own way, so what was formatted for the last one goes.
    @MainActor
    func testAnotherPlaceKeepsWhatWasCited() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let setup = WelcomeSetup(engine: engine)
        setup.start(firstRun: true)
        setup.send(.choose(place: .word))
        setup.record(.opened)
        let picker = fixture.client()
        let citation = try await practice(picker, "apa")
        setup.land(try XCTUnwrap(citation.completed), citation.cited)
        setup.send(.back)
        setup.send(.choose(place: .latex))
        await setup.settle()
        XCTAssertTrue(setup.landed)
        XCTAssertEqual(setup.style, "cite")
        XCTAssertEqual(setup.cited.first?.output, "apa")
        let paper = try await engine.requestPickerPracticePaper(
            PickerPracticePaperRequest(citations: setup.cited.map(\.items), output: setup.output))
        XCTAssertEqual(paper.citations, ["\\cite{shannon1948}"])
    }

    @MainActor
    func testEveryPlaceCitesItsOwnWay() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        for place in SettingsDeclaration.onboarding.places {
            let cited = try await practice(engine, place.output)
            XCTAssertEqual(cited.completed, place.citation, "The opening shows what \(place.id) really gets")
            let paged = try await practice(engine, place.output, words: "Turing 433")
            XCTAssertTrue(paged.completed?.contains("433") == true)
            for style in place.styles {
                let paper = try await engine.requestPickerPracticePaper(
                    PickerPracticePaperRequest(citations: [cited.cited, paged.cited], output: style.output))
                XCTAssertEqual(paper.citations.count, 2, style.output)
                XCTAssertTrue(paper.citations.last?.contains("433") == true, style.output)
                XCTAssertEqual(paper.references.isEmpty, place.holdsKeys && style.output == place.output, style.output)
            }
        }
    }

    @MainActor
    func testDoneKeepsThePlaceOnlyTheFirstTime() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        for firstTime in [true, false] {
            let fixture = try Fixture()
            try fixture.identifyDaemon()
            let engine = fixture.client()
            if !firstTime { _ = try await engine.chooseLibrary(fixture.library) }
            var saved: SettingsResult?
            let welcome = WelcomeWindow(engine: engine, shortcuts: OpeningShortcuts(engine: engine, action: {}, updateMenu: { _ in }),
                                        loginItem: LoginItem(), libraries: LibrarySources(), updates: nil,
                                        useSource: { _, _ in }, tryPractice: {}) { saved = $0 }
            welcome.showWindow(nil)
            try await eventually { welcome.loadForReview() }
            if firstTime { welcome.didSave(try await engine.chooseLibrary(fixture.library)) }
            XCTAssertEqual(welcome.setup.firstTime, firstTime, "Choosing a library is part of the first time")
            welcome.setup.send(.choose(place: .latex))
            welcome.setup.send(.skip)
            welcome.setup.send(.next)
            await welcome.setup.settle()
            XCTAssertEqual(welcome.setup.step, .ready)
            welcome.advance { XCTFail("Done cannot start another practice") }
            try await eventually { welcome.setup.place == nil && welcome.window?.isVisible == false }
            // Someone who cites by key sees each row's key.
            if firstTime {
                try await eventually { saved?.preferences.rowCitekey == true }
            } else {
                let kept = try await engine.readSettings()
                XCTAssertFalse(kept.preferences.rowCitekey, "Seeing the introduction again changes nothing")
            }
            XCTAssertNil(welcome.setup.place)
        }
    }

    @MainActor
    func testWelcomeLoadsEngineSettingsAndClosesWithEscape() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let fresh = try await engine.readSettings()
        XCTAssertTrue(fresh.firstRun)
        XCTAssertTrue(fresh.preferences.recentCitations)
        XCTAssertTrue(fresh.preferences.learnSearch)

        let shortcuts = OpeningShortcuts(engine: engine, action: {}, updateMenu: { _ in })
        var applied = 0
        let welcome = WelcomeWindow(engine: engine, shortcuts: shortcuts, loginItem: LoginItem(),
                                    libraries: LibrarySources(), updates: nil,
                                    useSource: { _, _ in }, tryPractice: {}) { _ in applied += 1 }
        welcome.showWindow(nil)
        defer { welcome.close() }
        try await eventually { welcome.loadForReview() }
        XCTAssertGreaterThanOrEqual(applied, 1, "The welcome applies what the engine read")

        let saved = try await engine.chooseLibrary(fixture.library)
        welcome.didSave(saved)
        XCTAssertFalse(saved.firstRun)

        let window = try XCTUnwrap(welcome.window)
        let visible = try XCTUnwrap(window.screen).visibleFrame.size
        XCTAssertEqual(window.contentMinSize, NSSize(width: min(760, visible.width), height: min(540, visible.height)))
        guard window.contentMinSize != .zero else { return }
        window.setContentSize(window.contentMinSize)
        XCTAssertEqual(window.contentRect(forFrameRect: window.frame).size, window.contentMinSize)
        welcome.showMomentForReview(.cite)
        welcome.setup.record(.opened)
        welcome.setup.land("(Shannon, 1948)", [])
        await welcome.setup.settle()
        welcome.cancelOperation(nil)
        XCTAssertFalse(window.isVisible, "Escape closes the welcome")
        welcome.showWindow(nil)
        XCTAssertEqual(welcome.setup.step, .cite)
        XCTAssertEqual(welcome.setup.cited.map(\.text), ["(Shannon, 1948)"])
    }

    /// The last page records the shortcut in the Welcome window as Settings does.
    @MainActor
    func testTheShortcutStepRecordsEveryKey() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let shortcuts = OpeningShortcuts(engine: engine, action: {}, updateMenu: { _ in })
        let welcome = WelcomeWindow(engine: engine, shortcuts: shortcuts, loginItem: LoginItem(),
                                    libraries: LibrarySources(), updates: nil,
                                    useSource: { _, _ in }, tryPractice: {}) { _ in }
        let window = try XCTUnwrap(welcome.window)

        welcome.showMomentForReview(.ready)
        await welcome.setup.settle()
        welcome.recordShortcut()
        let quit = try keyEvent("q", key: UInt16(kVK_ANSI_Q), flags: NSEvent.ModifierFlags.command, to: window)
        XCTAssertTrue(window.performKeyEquivalent(with: quit), "⌘Q goes to the recorder, not the app")
        XCTAssertEqual(shortcuts.issue, .shortcutReserved)

        shortcuts.beginRecording()
        let f19 = try XCTUnwrap(UnicodeScalar(NSF19FunctionKey))
        try send(String(f19), key: UInt16(kVK_F19), flags: [.control, .option, .shift, .command], to: window)
        try await eventually { !shortcuts.saving }
        let saved = try await engine.readSettings()
        XCTAssertEqual(saved.shortcut, "Control+Alt+Shift+Command+F19")
    }
}
