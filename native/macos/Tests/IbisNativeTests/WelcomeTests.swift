import AppKit
import Carbon
import XCTest
@testable import IbisNative

final class WelcomeTests: XCTestCase {
    @MainActor
    func testWelcomePracticeCompletesInsideIbis() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library, writeCitation: { _ in
            XCTFail("Welcome practice cannot write to the clipboard")
            return 0
        })
        defer { store.dismiss() }
        let setup = WelcomeSetup()
        store.practiceProgress = { setup.record($0) }
        var landed: String?
        store.practiceCompleted = { citation, _ in landed = citation }
        setup.choose(try place(.word))
        store.presentPractice(setup.practiceWords, output: setup.output, destination: "Chapter 1")
        try await eventually { store.settled && store.practicing }
        XCTAssertEqual(setup.progress, [.opened])
        store.type("")
        XCTAssertFalse(setup.progress.contains(.typed))
        XCTAssertEqual(store.practiceDestination, "Chapter 1")
        store.type("settings")
        try await eventually { store.settled && store.rows.first?.command == .settings }
        XCTAssertNil(store.practiceResult?.preview)
        store.deliver(runAction: true)
        try await eventually { store.settled && store.query.isEmpty }
        XCTAssertNil(landed)
        store.type("shann")
        try await eventually { store.settled && store.practiceResult?.preview != nil }
        XCTAssertEqual(setup.instruction?.event, .typed)
        store.type("shannon")
        try await eventually { store.settled && store.practiceResult?.preview != nil }
        XCTAssertEqual(setup.progress, [.opened, .typed])
        XCTAssertEqual(store.sections.first?.heading, true)
        store.deliver()
        try await eventually { store.practiceResult?.completed?.contains("Shannon") == true }
        XCTAssertEqual(landed, store.practiceResult?.completed)
        XCTAssertEqual(setup.progress, [.opened, .typed, .submitted])
    }

    @MainActor
    func testTheIntroductionGoesOnBackAndSkips() throws {
        let setup = WelcomeSetup()
        XCTAssertTrue(setup.opening)
        XCTAssertFalse(setup.practising, "Nothing to practise before a place is chosen")
        setup.choose(try place(.latex))
        XCTAssertEqual(setup.step, .cite)
        XCTAssertEqual(setup.instruction?.event, .opened)
        setup.record(.opened)
        XCTAssertEqual(setup.instruction?.event, .typed)
        setup.returnToPage()
        XCTAssertEqual(setup.instruction?.event, .opened, "Escape leaves the shortcut ready to try again")
        setup.record(.submitted)
        XCTAssertFalse(setup.progress.contains(.typed))
        setup.land("(Shannon, 1948)", [])
        XCTAssertTrue(setup.landed)
        setup.next()
        XCTAssertEqual(setup.step, .page)
        XCTAssertFalse(setup.landed)
        XCTAssertTrue(setup.progress.isEmpty)
        setup.land("(Darwin, 1859, p. 1)", [])
        setup.land("(Turing, 1950, p. 433)", [])
        XCTAssertEqual(setup.cited.map(\.text), ["(Shannon, 1948)", "(Turing, 1950, p. 433)"], "Citing again replaces")
        setup.skip()
        XCTAssertEqual(setup.step, .library, "Skipping practice still sets up the references")
        setup.next()
        XCTAssertEqual(setup.step, .ready)
        setup.next()
        XCTAssertEqual(setup.step, .ready)
        setup.back()
        setup.back()
        XCTAssertEqual(setup.step, .page, "Back returns to where Skip was pressed")
        setup.back()
        XCTAssertTrue(setup.landed, "The page keeps what was cited")
        setup.back()
        XCTAssertTrue(setup.opening, "The choice of a place stands before the first step")
        XCTAssertEqual(setup.sceneTime, WelcomeStage.end, "Back goes straight to the choice")
        XCTAssertEqual(setup.place?.id, .latex)
        setup.reset()
        XCTAssertNil(setup.place)
        XCTAssertTrue(setup.cited.isEmpty)
        XCTAssertEqual(setup.firstTime, false, "Done without a library still finishes this introduction")
    }

    @MainActor
    func testOpeningResumesAndPagesFitAboveTheDock() throws {
        let setup = WelcomeSetup()
        setup.sceneTime = 5
        setup.play()
        setup.pause()
        XCTAssertGreaterThanOrEqual(try XCTUnwrap(setup.sceneTime), 5)
        for size in [MacLayout.welcomeSize, CGSize(width: 760, height: 540)] {
            for place in WelcomeStage.pages {
                let page = try XCTUnwrap(WelcomeStage.frame(of: place.id, focus: place.id, in: size))
                XCTAssertTrue(CGRect(origin: .zero, size: size).contains(page))
                XCTAssertGreaterThan(page.minY, 150)
                XCTAssertLessThan(page.maxY, size.height - 100)
            }
        }
    }

    /// Another place shows the same citations its own way, so what was formatted for the last one goes.
    @MainActor
    func testAnotherPlaceKeepsWhatWasCited() throws {
        let setup = WelcomeSetup()
        setup.choose(try place(.latex))
        setup.land("(Shannon, 1948)", [])
        XCTAssertEqual(setup.output, "cite")
        setup.back()
        setup.choose(try place(.word))
        XCTAssertEqual(setup.output, "apa")
        XCTAssertEqual(setup.style, "apa")
        XCTAssertTrue(setup.landed)
    }

    @MainActor
    func testEveryPlaceCitesItsOwnWay() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        for place in SettingsDeclaration.onboarding.places {
            _ = try await engine.openPractice(PickerWords.language, output: place.output)
            _ = try await engine.practice(.type(query: "shannon"))
            let cited = try await engine.practice(.complete)
            XCTAssertEqual(cited.completed, place.citation, "The opening shows what \(place.id) really gets")
            _ = try await engine.openPractice(PickerWords.language, words: "Turing 433", output: place.output)
            _ = try await engine.practice(.type(query: "Turing 433"))
            let paged = try await engine.practice(.complete)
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
            welcome.setup.choose(try place(.latex))
            welcome.finish()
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

    private func place(_ id: OnboardingPlaceId) throws -> OnboardingPlace {
        try XCTUnwrap(SettingsDeclaration.onboarding.places.first { $0.id == id })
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
        welcome.showMomentForReview(.cite)
        welcome.setup.land("(Shannon, 1948)", [])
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
