import AppKit
import Carbon
import CIbisNative
import CoreGraphics
import XCTest
@testable import IbisNative

final class PickerTests: XCTestCase {
    func testRevealIncludesTheFirstResultsHeadingWhenItFits() {
        let item = ItemRef(key: "atlas", library: "fixture")
        func reveal(height: CGFloat, offset: CGFloat) -> CGFloat? {
            PickerResultsLayout(order: [item], rows: [item: CGRect(x: 0, y: 24, width: 600, height: 54)],
                                contentHeight: 160, viewport: CGRect(x: 0, y: 0, width: 600, height: height),
                                offset: offset).revealOffset(for: item)
        }
        XCTAssertEqual(reveal(height: 80, offset: 12), 0)
        XCTAssertEqual(reveal(height: 62, offset: 0), 16)
        XCTAssertNil(reveal(height: 80, offset: 0))
    }

    @MainActor
    func testResultRowSpeaksAvailableDatesAfterTheByline() {
        for date in [nil, "read 2025-03-04"] as [String?] {
            let row = PickerRow(about: nil, authorCount: 2, authors: ["Jon Aster", "Lena Brook"],
                                bylines: ["Jon Aster, Lena Brook · Estuary Institute", "Aster, Brook"],
                                citation: nil, citationKey: "aster-report", cite: "fixture", command: nil,
                                dateText: date, firstAuthor: "Aster", flag: nil,
                                fullByline: "Jon Aster, Lena Brook · Estuary Institute",
                                id: ItemRef(key: "aster-report", library: "fixture"), itemType: "report",
                                journal: "Estuary Institute", kind: .report, kindLabel: "Report",
                                lineParts: [], marks: nil, matchReasons: ["Matches the title"], sentence: nil, title: "Invented estuary report", year: nil)
            let view = ResultRow(row: row, highlighted: true, emphasized: true, added: true,
                                 note: nil, number: 1, size: .small)
            let byline = ["Invented estuary report", "Jon Aster", "Lena Brook", "Estuary Institute", "Matches the title"]
            let tail = [PickerWords.text(.cited), "Report", "aster-report"]
            XCTAssertEqual(view.spokenLabel, (byline + [date].compactMap { $0 } + tail).joined(separator: ", "))
        }
    }

    @MainActor
    func testAClosestMatchKeepsItsMissingWordInEveryRowSize() {
        let missing = PickerLinePart(priority: 3, text: "Missing “2019”")
        let row = PickerRow(about: nil, authorCount: 1, authors: ["Ada Moss"], bylines: ["Ada Moss"], citation: nil,
                            citationKey: nil, cite: "fixture", command: nil, dateText: "2018", firstAuthor: "Moss",
                            flag: nil, fullByline: "Ada Moss", id: ItemRef(key: "moss", library: "fixture"),
                            itemType: "book", journal: nil, kind: .book, kindLabel: "Book",
                            lineParts: [PickerLinePart(priority: 1, text: "Moss"), missing], marks: nil,
                            matchReasons: [missing.text, "Matches “tides”"], sentence: nil, title: "Invented tides",
                            year: "2018")
        for size in [Density.small, .medium, .large] {
            let view = ResultRow(row: row, highlighted: false, emphasized: false, added: false,
                                 note: nil, number: nil, size: size)
            XCTAssertTrue(view.bylineParts.contains(missing))
            XCTAssertTrue(view.spokenLabel.contains("Missing “2019”, Matches “tides”"))
        }
    }

    func testAPlusKeyChordKeepsThePlusKeyAndItsModifier() throws {
        let plus = try XCTUnwrap(PickerActionKey(PickerKeyChord(key: "+", modifiers: [.control])))
        XCTAssertEqual(plus.key, "+")
        XCTAssertEqual(plus.modifiers, .control)
        XCTAssertEqual(plus.glyph, "⌃+")
        XCTAssertTrue(plus.matches("+", modifiers: .control))
        XCTAssertFalse(plus.matches("+", modifiers: []))
        // Shift types the plus, so the pressed keys carry it and still match.
        XCTAssertTrue(plus.matches("+", modifiers: [.control, .shift]))
        XCTAssertFalse(plus.matches("+", modifiers: [.control, .option]))
        let letter = try XCTUnwrap(PickerActionKey(PickerKeyChord(key: "y", modifiers: [.command])))
        XCTAssertFalse(letter.matches("y", modifiers: [.command, .shift]))
        XCTAssertEqual(PickerKeyChord(key: "+", modifiers: [.control]).words, "Control++")
        let function = try XCTUnwrap(PickerActionKey(PickerKeyChord(key: "F5", modifiers: [.alt, .shift, .command])))
        XCTAssertEqual(function.modifiers, [.option, .shift, .command])
        XCTAssertEqual(function.glyph, "⌥⇧⌘F5")
    }

    @MainActor
    func testOpeningShortcutPreservesIntentAndRejectsPickerCommands() throws {
        let logical = try OpeningShortcut.parse("Cmd+Option+Shift+Y")
        let physical = try OpeningShortcut.parse("Cmd+Option+Shift+KeyY")
        XCTAssertEqual(logical.savedValue, "Alt+Shift+Command+Y")
        XCTAssertEqual(physical.savedValue, "Alt+Shift+Command+KeyY")
        XCTAssertNotEqual(logical, physical)
        for (input, expected) in [("Shift+Y", ShortcutRefusal.needsModifier),
                                  ("Command+Q", .reserved), ("Option+Enter", .reserved),
                                  ("Control+Unknown", .invalid)] {
            XCTAssertThrowsError(try OpeningShortcut.parse(input)) { XCTAssertEqual($0 as? ShortcutRefusal, expected) }
        }
    }

    @MainActor
    func testHotKeyKeptUntilReplacementIsCommitted() throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let hotKey = HotKey {}
        let first = try OpeningShortcut.parse("Control+Alt+Shift+Command+F18")
        let next = try OpeningShortcut.parse("Control+Alt+Shift+Command+F19")
        guard hotKey.register(first) else { throw XCTSkip("The fixture shortcut is already in use.") }
        XCTAssertTrue(hotKey.reserve(next))
        XCTAssertEqual(hotKey.registered, first)
        hotKey.discardReservation()
        XCTAssertEqual(hotKey.registered, first)
        XCTAssertTrue(hotKey.reserve(next))
        hotKey.commitReservation()
        XCTAssertEqual(hotKey.registered, next)
    }

    @MainActor
    func testSettingsRecorderCancelsAndSavesItsAcceptedShortcut() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let shortcuts = OpeningShortcuts(engine: engine, action: {}, updateMenu: { _ in })
        let settings = NativeSettingsWindow(engine: engine, shortcuts: shortcuts, loginItem: LoginItem()) { _ in }
        let window = try XCTUnwrap(settings.window)
        let flags: NSEvent.ModifierFlags = [.control, .option, .shift, .command]
        let old = try OpeningShortcut.parse("Control+Alt+Shift+Command+F18")
        let writ = try await engine.setShortcut(old.savedValue)
        shortcuts.restore(writ.shortcut)
        guard shortcuts.active == old else { throw XCTSkip("The fixture shortcut is already in use.") }

        shortcuts.beginRecording()
        try send("\u{1b}", key: UInt16(kVK_Escape), to: window)
        XCTAssertFalse(shortcuts.recording)
        XCTAssertEqual(shortcuts.active, old)

        shortcuts.beginRecording()
        let quit = try keyEvent("q", key: UInt16(kVK_ANSI_Q), flags: [.command], to: window)
        XCTAssertTrue(window.performKeyEquivalent(with: quit))
        XCTAssertEqual(shortcuts.issue, .shortcutReserved)
        XCTAssertEqual(shortcuts.active, old)

        shortcuts.beginRecording()
        let f19 = try XCTUnwrap(UnicodeScalar(NSF19FunctionKey))
        try send(String(f19), key: UInt16(kVK_F19), flags: flags, to: window)
        try await eventually { !shortcuts.saving }
        let saved = try await fixture.client().readSettings()
        XCTAssertEqual(saved.shortcut, "Control+Alt+Shift+Command+F19")
        XCTAssertEqual(shortcuts.active?.savedValue, saved.shortcut)
    }

    @MainActor
    func testWordGrantNeverPastesFixedTextAfterInsertionRefusal() async throws {
        let word = "com.microsoft.Word"
        let cases: [(String, WordInsertion, DeliveryEffect, Int)] = [
            (word, .written(edited: 0, stale: nil), .wordInserted, 0),
            (word, .damaged(message: "Vale"), .writeFailed, 0),
            (word, .refused(reason: .zotero), .writeFailed, 0),
            (word, .trackingOff, .unknown(uncertainty: .wordField), 0),
            (word, .unconfirmed, .unknown(uncertainty: .wordField), 0),
            ("com.apple.TextEdit", .written(edited: 0, stale: nil), .writeFailed, 0),
        ]
        for (front, answer, expected, writes) in cases {
            let fixture = try Fixture()
            let engine = EngineClient(binary: fixture.binary, configuration: fixture.configuration,
                                      nativePaste: { _, _, _ in front == word ? IbisPasted : IbisTargetChanged }, frontApp: { front },
                                      insertWord: { citation, _ in
                XCTAssertEqual(front, word)
                XCTAssertEqual(citation.references.count, 1)
                return answer
            })
            var pasted: [String] = []
            let store = PickerStore(engine: engine, file: fixture.library, writeCitation: { grant in
                pasted.append(grant.text)
                return 1
            }, nativePasteDecision: { _, _ in IbisPasted })
            var receipt: (String, DeliveryEffect)?
            store.didReceiveDelivery = { text, effect in
                receipt = (text, effect)
            }
            store.present(app: word, name: "Word", pid: 42)
            defer { store.dismiss() }
            try await eventually { store.libraryReady && store.settled }
            store.useFormatOnce("apa")
            store.type("north")
            try await eventually { store.settled && store.canRun(.deliver) }
            XCTAssertEqual(store.deliveryTitle, PickerWords.text(.paste, "Word"))
            store.deliver()
            try await eventually { !store.returnPending && !store.isDelivering }
            if expected == .writeFailed {
                XCTAssertEqual(store.engineNotice?.command, .deliver)
                XCTAssertFalse(store.query.isEmpty, "The citation stays in the picker")
            } else if expected == .wordInserted {
                XCTAssertNil(receipt, "Confirmed insertion needs no desktop notice")
                XCTAssertNil(store.clientProblem)
            } else {
                XCTAssertEqual(receipt?.1, expected)
            }
            XCTAssertEqual(pasted.count, writes)
        }
    }

    @MainActor
    func testManuscriptShortcutOffersTheDocumentsOwnFileWithoutSwitching() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let client = fixture.client()
        let store = PickerStore(engine: client, file: nil)
        defer { store.dismiss() }
        let draft = fixture.root.appendingPathComponent("Estuary notes.md")
        let other = fixture.root.appendingPathComponent("Other draft.md")
        let library = fixture.root.appendingPathComponent("tides.bib")
        for file in [draft, other] {
            try Data("---\nbibliography: tides.bib\n---\n".utf8).write(to: file)
        }
        try Data("@book{vale,title={Invented Tides},author={Vale, Ann}}".utf8).write(to: library)
        let editor = "com.apple.TextEdit"
        store.present(app: editor, foregroundDocument: draft.absoluteString)
        try await eventually { store.settled && store.highlightCard?.title == "tides.bib" }
        XCTAssertFalse(store.libraryReady)
        store.send(.suggestDocument(path: draft.path))
        try await eventually { store.settled && store.highlightCard?.kind == .documentLibrary }
        store.send(.useDocumentLibrary(shown: try XCTUnwrap(store.state?.revision)))
        try await eventually { store.settled && store.libraryReady }
        XCTAssertEqual(store.catalog?.libraries.first?.name, "tides.bib")
        store.applySettings(try await client.readSettings())
        XCTAssertTrue(store.canSuggestManuscript)

        store.present(app: editor, foregroundDocument: other.absoluteString)
        try await eventually { store.settled && store.highlightCard?.kind == .documentLibrary }
        store.present(app: editor, foregroundDocument: draft.absoluteString)
        try await eventually { store.settled && store.highlightCard?.title == "tides.bib" }
        XCTAssertFalse(store.libraryReady)
        store.applySettings(try await client.changeSettings(.clearHistory))
        store.present(app: editor, foregroundDocument: draft.absoluteString)
        try await eventually { store.settled && store.highlightCard?.kind == .documentLibrary }
        XCTAssertFalse(store.libraryReady)
    }

    @MainActor
    func testPickerShowsWhatReturnWillDoForTheCapturedTarget() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let partial = fixture.root.appendingPathComponent("PartlyReadable.csv")
        try Data("""
        type,title,author,issued
        book,A good invented row,"Doe, Jane",2026
        book,One cell too many,"Doe, Jane",2026,extra
        """.utf8).write(to: partial)
        let refusals: [(IbisDelivery, CopyReason)] = [
            (IbisCopyOnly, .copyOnly), (IbisSecureField, .secureField), (IbisAccessibilityRequired, .accessibilityRequired),
        ]
        for (decision, reason) in refusals {
            let library = decision == IbisCopyOnly ? partial : fixture.library
            let store = PickerStore(engine: fixture.client(), file: library) { pid, _ in
                XCTAssertEqual(pid, 42)
                return decision
            }
            store.present(app: fixture.opening.app, name: "TextEdit", pid: 42)
            try await eventually { store.libraryReady && store.settled }
            if decision == IbisCopyOnly {
                XCTAssertEqual(store.engineNotice?.status?.cause, .libraryWarnings)
            }
            store.useFormatOnce("apa")
            store.type("invented")
            try await eventually { store.canRun(.deliver) && store.settled }
            XCTAssertEqual(store.deliveryTitle, PickerWords.text(.copyCitation))
            XCTAssertEqual(store.screen?.deliveryPlan.reason, reason)
            if decision == IbisCopyOnly {
                XCTAssertFalse(store.hasNotice)
            } else {
                XCTAssertEqual(store.engineNotice?.text, store.screen?.deliveryPlan.recovery)
            }
            store.dismiss()
        }

        let store = PickerStore(engine: fixture.client(), file: fixture.library) { _, _ in IbisPasted }
        store.present(app: fixture.opening.app, name: "TextEdit", pid: 42)
        defer { store.dismiss() }
        try await eventually { store.libraryReady && store.settled }
        store.type("north")
        store.add()
        store.type("bridges")
        store.add()
        try await eventually { store.settled && store.added.count == 2 && store.canRun(.deliver) }
        XCTAssertTrue(store.deliveryTitle.contains(PickerWords.text(.paste, "TextEdit")), store.deliveryTitle)
        XCTAssertTrue(store.deliveryTitle.contains("2"), store.deliveryTitle)
        let settledCitation = store.state?.screen.preview?.text
        store.pasteTargetActivated(43)
        try await eventually { store.settled && store.screen?.deliveryPlan.reason == .targetChanged }
        XCTAssertTrue(store.deliveryTitle.contains(PickerWords.text(.copyCitation)), store.deliveryTitle)
        XCTAssertEqual(store.engineNotice?.text, store.screen?.deliveryPlan.recovery)
        XCTAssertEqual(store.state?.screen.preview?.text, settledCitation)
    }

    @MainActor
    func testCheckLibraryReturnsToTheSameCitationEditor() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        let library = fixture.root.appendingPathComponent("Islands.bib")
        try Data("""
            @book{atlas, title={Island Atlas}, author={Vale, Ann}, year={2022}}
            @book{tide, title={Tide Tables}, author={Moss, Cy}, year={2020}}
            @book{broken, title={Unclosed
            """.utf8).write(to: library)
        try FileManager.default.createDirectory(at: fixture.settings.deletingLastPathComponent(),
                                                withIntermediateDirectories: true)
        try Data(#"{"online_actions":false,"show_tips":false}"#.utf8).write(to: fixture.settings)
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: library, nativePasteDecision: { _, _ in IbisPasted })
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences())
        let home = HomeStore(engine: fixture.client(), libraryFile: library, openPicker: {},
                             useLibrary: { _ in }, dropPDF: { _ in })
        let window = HomeWindow(store: home, additions: nil) { panel.returnFromLibraryCheck() }
        panel.checkLibrary = { [weak panel] in
            panel?.stepAsideForLibraryCheck()
            home.checkLibraryFromPicker()
            window.showWindow(nil)
        }
        store.present(app: "com.apple.TextEdit", name: "TextEdit", pid: 42)
        panel.show()
        defer {
            panel.checkLibrary = nil
            if window.window?.isVisible == true { window.close() }
            panel.dismiss()
        }
        try await eventually { panel.isVisible && store.libraryReady && store.settled }
        store.type("vale 17")
        store.add()
        store.type("moss 32")
        store.add()
        try await eventually { store.settled && store.added.count == 2 && store.canRun(.checkLibrary) }
        let target = try XCTUnwrap(store.added.last?.target)
        store.edit(target)
        let opening = store.openingGeneration
        let details = store.added.map(\.details)
        XCTAssertTrue(store.run(.checkLibrary))
        try await eventually { home.libraryPane == .check && !home.busy }
        XCTAssertFalse(panel.isVisible)
        store.pasteTargetActivated(ProcessInfo.processInfo.processIdentifier)
        window.close()
        try await eventually { panel.isVisible }
        XCTAssertEqual(store.openingGeneration, opening)
        XCTAssertEqual(store.added.map(\.details), details)
        XCTAssertEqual(store.editingTarget, target)
        XCTAssertTrue(store.citationDetailsOpen)
        XCTAssertFalse(panel.returnFromLibraryCheck())
        XCTAssertTrue(store.isOriginalTarget(42))
        XCTAssertEqual(store.pasteDecision, IbisPasted)

        panel.stepAsideForLibraryCheck()
        store.pasteTargetActivated(43)
        panel.focusSearch()
        XCTAssertFalse(panel.returnFromLibraryCheck())
        XCTAssertFalse(store.isOriginalTarget(42))
        XCTAssertEqual(store.pasteDecision, IbisTargetChanged)
    }

    @MainActor
    func testTheShortcutOverAnotherAppTakesThatAppAndKeepsTheCitation() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library, nativePasteDecision: { _, _ in IbisPasted })
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences())
        panel.pinned = ("com.apple.TextEdit", "TextEdit", NSScreen.main)
        panel.shortcutPressed(overAnotherApp: true)
        defer { panel.dismiss() }
        try await eventually { store.libraryReady && store.settled }
        store.send(.setKeepOpen(on: true))
        store.type("north")
        store.add()
        try await eventually { store.settled && store.keepOpen && store.added.count == 1 }
        XCTAssertEqual(store.deliveryTitle, PickerWords.text(.paste, "TextEdit"))
        // Pages comes in front, and the shortcut is pressed there.
        panel.pinned = ("com.apple.iWork.Pages", "Pages", NSScreen.main)
        panel.shortcutPressed(overAnotherApp: true)
        XCTAssertTrue(panel.pickerIsOpen)
        try await eventually { store.libraryReady && store.settled && store.added.count == 1 }
        XCTAssertEqual(store.deliveryTitle, PickerWords.text(.paste, "Pages"))
        XCTAssertTrue(store.keepOpen)
        // With the keyboard in the picker, the same press closes it.
        panel.makeKeyAndOrderFront(nil)
        try await eventually { panel.isKeyWindow }
        panel.shortcutPressed(overAnotherApp: false)
        XCTAssertFalse(panel.pickerIsOpen)
    }

    @MainActor
    func testPickerResumesAfterLosingFocusAndStartsOverFromTheMenu() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences())
        panel.pinned = ("com.apple.TextEdit", "TextEdit", NSScreen.main)
        panel.summon()
        defer { panel.dismiss() }
        try await eventually { store.libraryReady && store.settled }
        store.type("see north 12")
        store.add()
        store.type("invented")
        store.move(1)
        // Losing focus can race the engine's replies. Reopen before they finish.
        panel.orderOut(nil)
        try await eventually { !panel.pickerIsOpen }
        panel.summon()
        try await eventually { store.settled && store.resumed != nil }
        XCTAssertEqual(store.query, "invented")
        XCTAssertEqual(store.added.first?.note, "p. 12")
        XCTAssertEqual(store.added.first?.details.prefix, "see")
        XCTAssertEqual(store.highlight, store.rows.last?.id)
        // Start Over has no key: ⌘⌫ stays the text field's own.
        XCTAssertNil(store.matchingAction("\u{7f}", modifiers: [.command]))
        XCTAssertTrue(store.run(.startOver))
        try await eventually { store.settled && store.resumed == nil }
        XCTAssertTrue(store.query.isEmpty)
        XCTAssertTrue(store.added.isEmpty)
        panel.dismiss()
        panel.summon()
        try await eventually { store.settled }
        XCTAssertNil(store.resumed)
    }

    @MainActor
    func testReadingThatCannotOpenReleasesTheRemainingParts() async throws {
        let fixture = try Fixture()
        let file = try fixture.shelf()
        try Data("@book{atlas,title={Invented Atlas},file={notes.txt}}".utf8).write(to: file)
        let notes = fixture.root.appendingPathComponent("notes.txt")
        try Data(String(repeating: "Invented paragraph.\n\n", count: 3000).utf8).write(to: notes)
        try fixture.identifyDaemon()
        let client = fixture.client()
        let store = PickerStore(engine: client, file: file)
        store.present(app: fixture.opening.app)
        defer { store.dismiss() }
        try await eventually { store.settled && store.libraryReady }
        store.type("atlas")
        try await eventually { store.settled && store.highlight != nil }
        let item = try XCTUnwrap(store.highlight)
        let menu = try await client.act(.rowAction(action: .attachments, item: item))
        guard case let .attachments(files, _, _, _, _)? = menu.effect else { return XCTFail("Missing attachments") }
        let id = try XCTUnwrap(files.first?.id)
        let read = PickerIntent.readAttachment(attachment: id, item: item, part: nil)
        let first = try await client.act(read)
        guard case let .reading(value)? = first.effect else { return XCTFail("Missing first part") }
        let part = try XCTUnwrap(value.next?.part)
        // There is no panel to present the second opening. A late turn must find no text.
        store.send(read)
        try await eventually { store.settled }
        XCTAssertNil(store.reading)
        let late = try await client.act(.readAttachment(attachment: id, item: item, part: part))
        guard case let .reading(result)? = late.effect else { return XCTFail("Missing turn") }
        XCTAssertTrue(result.turned && result.text.isEmpty && result.next == nil)
    }

    @MainActor
    func testTypedPagesAndDetailsStayWithTheirReference() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.present(app: fixture.opening.app)
        defer { store.dismiss() }
        try await eventually { store.canRun(.deliver) && store.settled }
        store.useFormatOnce("apa")
        let first = try XCTUnwrap(store.highlight)
        store.move(1)
        try await eventually { store.settled && store.highlight != first }
        let second = try XCTUnwrap(store.highlight)

        // What is typed around a search becomes the highlighted reference's page and prefix.
        store.type("see north 12")
        try await eventually { store.settled && store.canRun(.deliver) }
        XCTAssertEqual(store.citation.first?.details.prefix, "see")
        XCTAssertEqual(store.citation.first?.note, "p. 12")
        XCTAssertNotNil(store.state?.readsAs)
        XCTAssertTrue(store.state?.screen.preview?.text.contains("12") == true)

        // Adding clears the search and the citation stays while browsing.
        store.add()
        try await eventually { store.settled && store.added.count == 1 && store.query.isEmpty }
        let ticket = store.state?.screen.preview?.ticket
        store.type("invented nonexistent result")
        try await eventually { store.settled && store.sections.first?.word == "invented" }
        XCTAssertFalse(store.references.isEmpty)
        XCTAssertNil(store.highlight)
        XCTAssertEqual(store.screen?.enterAction, .deliver)
        XCTAssertEqual(store.added.count, 1)
        XCTAssertEqual(store.state?.screen.preview?.ticket, ticket)
        store.type("")
        try await eventually { store.settled && store.query.isEmpty }

        // Details edit one reference; a second added one keeps its own.
        let added = try XCTUnwrap(store.added.first)
        store.changeDetails(added.target, to: added.details.with(suffix: " under glass"))
        try await eventually { store.settled && store.state?.screen.preview?.text.contains("under glass") == true }
        store.toggle(added.row.id == second ? first : second)
        try await eventually { store.settled && store.added.count == 2 }
        XCTAssertEqual(store.entry(added.row.id)?.details.suffix, " under glass")
        store.remove(try XCTUnwrap(store.added.last?.target))
        try await eventually { store.settled && store.added.count == 1 }
        store.run(.undo)
        try await eventually { store.settled && store.added.count == 2 }

        // Escape only closes. The button says how many references are waiting, and discarding
        // them is Start Over, which Undo takes back.
        XCTAssertFalse(store.escape())
        XCTAssertEqual(store.added.count, 2)
        XCTAssertTrue(store.deliveryTitle.contains("2"), store.deliveryTitle)
        store.startOver()
        try await eventually { store.settled && store.added.isEmpty }
        store.run(.undo)
        try await eventually { store.settled && store.added.count == 2 }
    }

    @MainActor
    func testKeysPressedWhileThePickerOpensRunOnceItIsOpen() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences())
        panel.pinned = ("com.apple.TextEdit", "TextEdit", NSScreen.main)
        panel.summon()
        defer { panel.dismiss(forDelivery: true) }
        // The second time the last screen's commands are known.
        for _ in 0..<2 {
            try await eventually { store.isOpening }
            try send("f", key: UInt16(kVK_ANSI_F), flags: [.command, .shift], to: panel)
            try send("v", key: UInt16(kVK_ANSI_V), to: panel)
            XCTAssertFalse(store.formatMenuOpen)
            try await eventually { store.formatMenuOpen && store.formatQuery == "v" }
            XCTAssertEqual(store.query, "")
            panel.dismiss(forDelivery: true)
            panel.summon()
        }
        try await eventually { store.isOpening }
        try send("\u{F701}", key: UInt16(kVK_DownArrow), flags: [.numericPad, .function], to: panel)
        try await eventually { store.settled && store.libraryReady && store.highlight == store.rows.dropFirst().first?.id }
        // Escape forgets what waits.
        panel.dismiss(forDelivery: true)
        panel.summon()
        try await eventually { store.isOpening }
        try send("f", key: UInt16(kVK_ANSI_F), flags: [.command, .shift], to: panel)
        try send("\u{1b}", key: UInt16(kVK_Escape), to: panel)
        XCTAssertFalse(panel.pickerIsOpen)
    }

    /// A library that takes longer to read than the picker to open: the commands that need it are still off.
    @MainActor
    func testKeysPressedWhileThePickerOpensWaitForASlowLibrary() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        let records = (0..<4000).map { #"{"id": "invented-\#($0)", "type": "book", "title": "Invented quay \#($0)"}"# }
        try Data("[\(records.joined(separator: ","))]".utf8).write(to: fixture.library)
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let gate = AsyncStream<Void>.makeStream()
        let store = PickerStore(engine: engine, file: fixture.library, libraryChange: { revision in
            var held = gate.stream.makeAsyncIterator()
            _ = await held.next()
            return try await engine.libraryChange(revision: revision)
        })
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences())
        panel.pinned = ("com.apple.TextEdit", "TextEdit", NSScreen.main)
        panel.summon()
        defer { panel.dismiss(forDelivery: true) }
        try await eventually { store.isOpening }
        try send("f", key: UInt16(kVK_ANSI_F), flags: [.command, .shift], to: panel)
        try send("v", key: UInt16(kVK_ANSI_V), to: panel)
        try await eventually { store.libraryLoading && !store.isOpening }
        XCTAssertFalse(store.canRun(.format), "The library was read before the picker opened, so this test shows nothing.")
        try await Task.sleep(for: .milliseconds(50))
        XCTAssertEqual(store.query, "")
        gate.continuation.yield()
        try await eventually { store.formatMenuOpen && store.formatQuery == "v" }
        XCTAssertEqual(store.query, "")
    }

    /// Sends the keys as a keyboard does: arrows carry the function and keypad flags.
    @MainActor
    func testArrowsAndDeleteWorkInCitationDetails() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences())
        panel.pinned = ("com.apple.TextEdit", "TextEdit", NSScreen.main)
        panel.summon()
        defer { panel.dismiss(forDelivery: true) }
        try await eventually { store.canRun(.deliver) && store.settled }
        store.useFormatOnce("apa")
        let first = try XCTUnwrap(store.highlight)
        store.move(1)
        try await eventually { store.settled && store.highlight != first }
        let second = try XCTUnwrap(store.highlight)
        store.toggle(first)
        try await eventually { store.settled && store.added.count == 1 }
        store.toggle(second)
        try await eventually { store.settled && store.added.count == 2 }
        store.openCitationDetails()
        try await eventually { store.focusedReference != nil && panel.firstResponder !== panel }

        func press(_ code: UInt16, _ character: String, _ flags: NSEvent.ModifierFlags = []) throws {
            panel.sendEvent(try XCTUnwrap(NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: flags, timestamp: 0,
                windowNumber: panel.windowNumber, context: nil, characters: character,
                charactersIgnoringModifiers: character, isARepeat: false, keyCode: code)))
        }
        let arrow: NSEvent.ModifierFlags = [.numericPad, .function]
        let shown = store.citation.map(\.row.id)
        try press(125, "\u{F701}", arrow)
        try await eventually { store.focusedReference?.item == shown[1] }
        try press(126, "\u{F700}", arrow.union(.option))
        try await eventually { store.settled && store.citation.map(\.row.id) == [shown[1], shown[0]] }
        try press(51, "\u{7F}")
        try await eventually { store.settled && store.citation.map(\.row.id) == [shown[0]] }
    }

    @MainActor
    func testCitationPopoverCancelsAndAppliesOnlyTheChosenOccurrence() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.present(app: fixture.opening.app)
        defer { store.dismiss() }
        try await eventually { store.settled && store.libraryReady }
        store.type("north 12")
        store.add()
        try await eventually { store.settled && store.added.count == 1 }
        let original = try XCTUnwrap(store.added.first)
        store.openCitationDetails()
        XCTAssertTrue(store.editingInPopover)
        XCTAssertFalse(store.addingPage)
        store.changeLocator(original.target, value: "99")
        XCTAssertTrue(store.escape())
        XCTAssertNil(store.editingTarget)
        XCTAssertEqual(store.details(for: original.target), original.details)

        store.repeatReference(original.target)
        try await eventually { store.settled && store.added.count == 2 }
        let repeated = try XCTUnwrap(store.added.last)
        store.openCitationDetails()
        store.editInContext(repeated.editTarget)
        store.chooseLocatorKind(repeated.target, .chapter)
        store.changeLocator(repeated.target, value: "3")
        let draft = store.details(for: repeated.target).with(prefix: "see").with(suffix: " here").with(form: .yearOnly)
        store.changeDetails(repeated.target, to: draft)
        XCTAssertEqual(store.entry(repeated.target)?.details, repeated.details)
        XCTAssertTrue(store.escape())
        XCTAssertTrue(store.citationDetailsOpen)
        XCTAssertEqual(store.locatorKind(for: repeated.target), repeated.locatorKind)
        XCTAssertEqual(store.details(for: repeated.target), repeated.details)

        store.editInContext(repeated.editTarget)
        store.changeDetails(repeated.target, to: draft)
        store.applyCitationDraft()
        try await eventually { store.settled && store.entry(repeated.target)?.details == draft }
        XCTAssertEqual(store.entry(original.target)?.details, original.details)
        XCTAssertEqual(draft.locator?.term, .chapter)
        XCTAssertEqual(draft.locator?.value, "3")
    }

    @MainActor
    func testShelfEditorFollowsTheRepeatedOccurrence() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.present(app: fixture.opening.app)
        defer { store.dismiss() }
        try await eventually { store.settled && store.libraryReady }
        store.type("north 12")
        store.add()
        try await eventually { store.settled && store.added.count == 1 }
        let first = try XCTUnwrap(store.added.first?.target)
        store.openCitationDetails()
        XCTAssertEqual(store.editingTarget, first)
        store.repeatReference(first)
        try await eventually { store.settled && store.added.count == 2 }
        let second = try XCTUnwrap(store.added.last?.target)
        XCTAssertNotEqual(first.occurrence, second.occurrence)
        store.closeCitationDetails()
        XCTAssertTrue(store.run(.page))
        XCTAssertEqual(store.editingTarget, second)
        store.changeLocator(second, value: "24")
        store.reorder(second, by: -1)
        try await eventually { store.settled && store.added.first?.target == second }
        XCTAssertEqual(store.editingTarget, second)
        store.remove(first)
        try await eventually { store.settled && store.added.count == 1 }
        XCTAssertEqual(store.editingTarget, second)
        store.run(.undo)
        try await eventually { store.settled && store.added.count == 2 }
        XCTAssertEqual(store.entry(first)?.details.locator?.value, "12")
        XCTAssertEqual(store.entry(second)?.details.locator?.value, "24")
        XCTAssertEqual(store.editingTarget, second)
    }

    @MainActor
    func testMultilineRISPasteKeepsTheImportSeparators() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.present(app: fixture.opening.app)
        defer { store.dismiss() }
        try await eventually { store.settled && store.libraryReady }

        let ris = "TY  - JOUR\r\nTI  - An Invented Observatory\r\nAU  - Vale, Ada\r\nER  -"
        store.type("replace me")
        XCTAssertTrue(store.pasteMultiline(ris, replacing: NSRange(location: 0, length: 10)))
        try await eventually { store.settled && store.state?.query == ris }
        XCTAssertNil(store.displayedQuery.rangeOfCharacter(from: .newlines))
        XCTAssertEqual(store.displayedQuery.utf16.count, ris.utf16.count)
        XCTAssertTrue(store.run(.addReference))
        try await eventually { store.settled && store.screen?.addition != nil }
        XCTAssertNil(store.screen?.lookupLine)
        XCTAssertNotEqual(store.engineNotice?.command, .enableOnlineLookup)
        XCTAssertEqual(store.references.first?.title, "An Invented Observatory")
    }

    @MainActor
    func testDroppedPDFShowsTheMatchingLibraryReferenceOffline() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.present(app: fixture.opening.app)
        defer { store.dismiss() }
        try await eventually { store.settled && store.libraryReady }

        let file = fixture.root.appendingPathComponent("Invented attachment.pdf")
        let title = "Invented bridges and their shadows"
        var page = CGRect(x: 0, y: 0, width: 200, height: 200)
        let pdf = try XCTUnwrap(CGContext(file as CFURL, mediaBox: &page, [kCGPDFContextTitle as String: title] as CFDictionary))
        pdf.beginPDFPage(nil)
        pdf.endPDFPage()
        pdf.closePDF()

        guard case let .lookUpPdf(path) = try await fixture.client().dropped([file], on: .picker) else {
            return XCTFail("a dropped PDF is looked up")
        }
        XCTAssertTrue(store.beginLookup(.lookupPdf(path: path)))
        try await eventually { store.settled && store.screen?.addition?.existing != nil }
        XCTAssertEqual(store.query, file.lastPathComponent)
        XCTAssertNotEqual(store.engineNotice?.command, .enableOnlineLookup)
        XCTAssertEqual(store.references.first?.title, title)
        XCTAssertTrue(store.screen?.addition?.citation.contains(title) == true)
        XCTAssertTrue(store.libraryReady)
    }

    @MainActor
    func testAnotherLibraryStartsAnewAndComingBackFindsTheCitation() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let store = PickerStore(engine: engine)
        var choseLibrary = false
        let panel = PickerPanel(store: store, chooseLibrary: { _ in choseLibrary = true }, defaults: MemoryPreferences())
        panel.pinned = ("com.apple.TextEdit", "TextEdit", NSScreen.main)
        panel.summon()
        defer { panel.dismiss() }
        try await eventually { store.settled && store.screen?.empty != nil }
        try await panel.waitForFocus("the picker takes the keyboard with nothing chosen") { panel.isKeyWindow }
        XCTAssertEqual(store.catalog?.libraries.map(\.kind), [])
        let offered = [store.screen?.empty?.primary?.id, store.screen?.empty?.secondary?.id]
        XCTAssertTrue(offered.contains(.chooseLibrary), "With nothing chosen, the picker offers a choice.")
        // The library command works with or without a detected Zotero source.
        try send("O", key: UInt16(kVK_ANSI_O), flags: [.command, .shift], to: panel)
        try await eventually { choseLibrary }
        _ = try await engine.chooseLibrary(fixture.library)
        store.useSavedLibrary()
        try await eventually { store.canRun(.deliver) && store.references.count == 2 }
        try await panel.waitForFocus("search takes the keyboard after choosing a library") {
            panel.searchField?.hasFocus == true
        }
        let search = try XCTUnwrap(panel.searchField)
        store.type("invented")
        try await eventually { store.settled && store.references.count == 2 }
        // ⇧↩ adds what is typed and highlighted and clears the search, which keeps the keyboard.
        try await panel.waitForFocus("search has the keyboard with results") { search.hasFocus }
        try send("\r", key: UInt16(kVK_Return), flags: [.shift], to: panel)
        try await eventually { store.settled && store.added.count == 1 && store.query.isEmpty }
        XCTAssertTrue(search.hasFocus)

        let replacement = fixture.root.appendingPathComponent("Replacement.csljson")
        try Data("""
        [{"id":"replacement","citation-key":"invented-replacement","type":"book",
          "title":"Invented replacement","author":[{"family":"Vale"}],"issued":{"date-parts":[[2024]]},
          "date-added":"2024-01-05"}]
        """.utf8).write(to: replacement)
        store.type("invented")
        try await eventually { store.settled }
        _ = try await engine.chooseLibrary(replacement)
        store.useSavedLibrary()
        try await eventually { store.settled && store.references.contains { $0.title == "Invented replacement" } }
        XCTAssertEqual(store.query, "", "Another library starts with an empty search")
        XCTAssertEqual(store.references.count, 1, "replaces the references of the file before it")
        XCTAssertTrue(store.added.isEmpty, "and has a citation of its own.")

        // Typed before Undo is answered, it is a search in the library that comes back.
        XCTAssertEqual(store.engineNotice?.command, .undo)
        store.run(.undo)
        store.type("invented")
        try await eventually { store.settled && store.libraryReady && store.references.count == 2 }
        XCTAssertEqual(store.query, "invented")
        XCTAssertEqual(store.added.count, 1, "The citation waited in its library.")
    }

    @MainActor
    func testRecordedCopyKeyReplacesCommandC() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        _ = try await engine.setKey(.keyCopy, "Control+Alt+Shift+F6")
        let store = PickerStore(engine: engine, file: fixture.library)
        defer { store.dismiss() }
        store.present(app: "com.example.writer")
        try await eventually { store.settled && store.libraryReady }
        let key = try XCTUnwrap(UnicodeScalar(NSF6FunctionKey))
        XCTAssertEqual(store.matchingAction(String(key), modifiers: [.control, .option, .shift]), .copy)
        XCTAssertNil(store.matchingAction("c", modifiers: .command))
        XCTAssertEqual(store.matchingAction("\r", modifiers: .option), .page)
    }

    /// The keyboard here is American, so each key keeps its place and only the typed letter is foreign.
    @MainActor
    func testALetterKeyWorksOnALayoutWithoutLatinLetters() throws {
        let window = NSWindow()
        for typed in ["л", "κ", "ن", "ל"] {
            let command = try keyEvent(typed, key: 40, flags: .command, to: window)
            XCTAssertEqual(command.shortcutCharacter, "k", typed)
            XCTAssertEqual(PickerActionKey.binding(for: command), "Command+k", typed)
            // Typing in the search field stays typing.
            XCTAssertEqual(try keyEvent(typed, key: 40, flags: [], to: window).shortcutCharacter, typed)
        }
        // A Latin layout keeps its own letter, wherever its key is.
        XCTAssertEqual(try keyEvent("j", key: 40, flags: .command, to: window).shortcutCharacter, "j")
    }

    @MainActor
    func testActivatingAPaletteRowRunsItsCommandAndRestoresTheSearch() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library, writeCitation: { _ in
            XCTFail("Activating an Add command cannot deliver a citation")
            return 0
        })
        defer { store.dismiss() }
        store.present(app: "com.example.writer")
        try await eventually { store.settled && store.libraryReady }
        store.type("lantern")
        try await eventually { store.settled && store.highlight != nil }
        let reference = store.highlight
        XCTAssertTrue(store.run(.actions))
        try await eventually { store.settled && store.inPalette }
        let command = try XCTUnwrap(store.rows.first { $0.command == .toggle }?.id)
        let other = try XCTUnwrap(store.rows.first { $0.id != command }?.id)
        store.highlight(other)
        try await eventually { store.settled && store.highlight == other }
        XCTAssertFalse(store.selectNumber(1))
        XCTAssertTrue(store.runPalette(row: command))
        try await eventually { store.settled && !store.inPalette }
        XCTAssertEqual(store.query, "lantern")
        XCTAssertEqual(store.readsAs, "Reference added.")
        XCTAssertEqual(store.added.first?.row.id, reference)
    }

    @MainActor
    func testEarlyReturnRunsOnceAndOnlyForTheQueryItWasPressedOn() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.present(app: "com.apple.TextEdit", name: "TextEdit")
        defer { store.dismiss() }
        // Return while the library opens, then new input before it settles: the press is dropped.
        store.deliver()
        XCTAssertTrue(store.returnPending)
        store.type("zzqxv")
        XCTAssertFalse(store.returnPending)
        try await eventually { store.settled && store.catalog != nil }
        // A refused query does not resubmit, and a later search is not delivered by the earlier press.
        store.deliver()
        try await eventually { !store.returnPending }
        XCTAssertFalse(store.isDelivering)
        store.type("north")
        try await eventually { store.settled && store.canRun(.deliver) }
        XCTAssertFalse(store.isDelivering)
        XCTAssertFalse(store.returnPending)
    }

    @MainActor
    func testCopyNeedsAConfirmedWriteAndTheSameClipboardAtTheFooter() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let grant = Grant()
        let engine = EngineClient(binary: fixture.binary, configuration: fixture.configuration, beforeGrant: { grant.hold() })
        let board = NSPasteboard.withUniqueName()
        defer { board.releaseGlobally() }
        var replaceAt = 0
        var checks = 0
        var published = 0
        var delivered = 0
        @MainActor func replace() {
            board.clearContents()
            XCTAssertTrue(board.setString("Invented note", forType: .string))
        }
        let store = PickerStore(engine: engine, file: fixture.library, writeCitation: { content in
            published = board.clearContents()
            XCTAssertTrue(board.setString(content.text, forType: .string))
            if replaceAt == 0 { replace() }
            return board.changeCount == published ? 1 : 0
        }, copyCurrent: { receipt in
            XCTAssertEqual(receipt, 1)
            checks += 1
            if checks == replaceAt { replace() }
            return board.changeCount == published
        }, nativePasteDecision: { _, _ in IbisCopied })
        store.didDeliver = { delivered += 1 }
        store.present(app: "com.apple.Terminal", name: "Terminal")
        defer { store.dismiss() }
        try await eventually { store.libraryReady && store.settled }
        store.type("lanterns")
        try await eventually { store.settled && store.highlight != nil }
        store.add()
        try await eventually { store.settled && store.added.count == 1 && store.canRun(.deliver) }
        let citation = try XCTUnwrap(store.screen?.preview?.text)
        // During publication, before acknowledgement, then while the receipt comes back.
        for step in 0...2 {
            replaceAt = step
            checks = 0
            let ticket = try XCTUnwrap(store.screen?.preview?.ticket)
            try await grant.press(store) {}
            XCTAssertEqual(checks, step)
            XCTAssertEqual(delivered, 0)
            XCTAssertEqual(board.string(forType: .string), "Invented note")
            XCTAssertEqual(store.engineNotice?.text, PickerWords.text(step == 0 ? .deliveryWriteFailed : .deliveryClipboardChanged))
            XCTAssertEqual(store.engineNotice?.command, .deliver)
            XCTAssertEqual(store.screen?.preview?.text, citation)
            XCTAssertNotEqual(store.screen?.preview?.ticket, ticket)
        }
        replaceAt = -1
        try await grant.press(store) {}
        XCTAssertEqual(delivered, 1)
        XCTAssertEqual(board.string(forType: .string), citation)
    }

    @MainActor
    func testDeliveryFinishesWhenWritingAndHidingGiveUpFocus() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        weak var picker: PickerPanel?
        let grant = Grant()
        let board = NSPasteboard.withUniqueName()
        defer { board.releaseGlobally() }
        var pasted = false
        let engine = EngineClient(binary: fixture.binary, configuration: fixture.configuration, nativePaste: { _, _, _ in
            DispatchQueue.main.sync {
                XCTAssertEqual(picker?.pickerIsOpen, false)
                picker?.windowDidResignKey(Notification(name: NSWindow.didResignKeyNotification))
                pasted = true
            }
            return IbisPasted
        }, beforeGrant: { grant.hold() })
        let store = PickerStore(engine: engine, file: fixture.library, writeCitation: { content in
            XCTAssertTrue(board.setString(content.text, forType: .string))
            picker?.store.panelKeyChanged(false)
            XCTAssertEqual(picker?.store.isDelivering, true)
            return 1
        }, nativePasteDecision: { _, _ in IbisPasted })
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences())
        picker = panel
        await panel.openOffscreen(on: try XCTUnwrap(NSScreen.main), app: "com.apple.TextEdit", name: "TextEdit")
        defer { panel.dismiss() }
        var delivered = false
        store.didDeliver = { delivered = true }
        try await eventually { store.libraryReady && store.settled }
        store.type("lanterns")
        try await eventually { store.settled && store.canRun(.deliver) }
        let citation = try XCTUnwrap(store.screen?.preview?.text)
        try await grant.press(store) { XCTAssertTrue(panel.pickerIsOpen) }
        XCTAssertEqual(board.string(forType: .string), citation)
        XCTAssertTrue(pasted)
        XCTAssertTrue(delivered)
    }

    @MainActor
    func testRetiringReturnAfterPublicationStopsTheNativePaste() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let paste = Grant()
        let engine = EngineClient(binary: fixture.binary, configuration: fixture.configuration, nativePaste: { receipt, peer, active in
            XCTAssertEqual(receipt, 42)
            XCTAssertEqual(active?(peer), true)
            paste.hold()
            XCTAssertEqual(active?(peer), false)
            return IbisCopied
        })
        let store = PickerStore(engine: engine, file: fixture.library, writeCitation: { _ in 42 },
                                nativePasteDecision: { _, _ in IbisPasted })
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences())
        await panel.openOffscreen(on: try XCTUnwrap(NSScreen.main), app: "com.apple.TextEdit", name: "TextEdit")
        defer { panel.dismiss() }
        try await eventually { store.libraryReady && store.settled }
        store.type("lanterns")
        try await eventually { store.settled && store.canRun(.deliver) }
        try await paste.press(store) {
            XCTAssertFalse(panel.pickerIsOpen)
            store.retireReturn()
        }
    }

    /// Hold a real grant on the engine queue until the main thread has acted.
    private final class Grant: Sendable {
        let arrived = DispatchSemaphore(value: 0)
        let release = DispatchSemaphore(value: 0)

        func hold() {
            arrived.signal()
            XCTAssertEqual(release.wait(timeout: .now() + 6), .success)
        }

        @MainActor
        func press(_ store: PickerStore, runAction: Bool = false, whileHeld: () async throws -> Void) async throws {
            store.deliver(runAction: runAction)
            try await eventually { self.arrived.wait(timeout: .now()) == .success }
            let task = try XCTUnwrap(store.deliveryTask)
            do {
                try await whileHeld()
                XCTAssertTrue(store.isDelivering)
            } catch {
                release.signal()
                await task.value
                throw error
            }
            release.signal()
            await task.value
            XCTAssertFalse(store.isDelivering)
        }
    }

    @MainActor
    func testDeliveryStopsWhenTheEditorDisconnectsDuringTheGrant() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        let grant = Grant()
        weak var picker: PickerPanel?
        do {
            _ = try await withEditorRequest(fixture, query: "format=citet&clipboard=1", beforeGrant: { grant.hold() },
                                            onEnd: { picker?.editorRequestEnded($0) }) { engine, id, disconnect in
                let store = PickerStore(engine: engine, file: fixture.library, writeCitation: { _ in
                    XCTFail("The editor has gone away.")
                    return 1
                })
                let panel = PickerPanel(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences())
                picker = panel
                XCTAssertTrue(panel.summonForEditor(id))
                defer { panel.dismiss() }
                try await eventually { panel.isVisible && store.libraryReady && store.settled }
                store.type("lanterns")
                try await eventually { store.settled && store.canRun(.deliver) }
                try await grant.press(store) {
                    disconnect()
                    try await eventually { !panel.pickerIsOpen }
                }
                await store.dismissal?.value
            }
            XCTFail("The disconnected editor received a reply.")
        } catch let error as URLError {
            XCTAssertEqual(error.code, .cancelled)
        }
    }

    @MainActor
    func testDeliveryStopsOnLeavingOrEscapeAndKeepsTheDraftAndUndo() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let grant = Grant()
        let engine = EngineClient(binary: fixture.binary, configuration: fixture.configuration, beforeGrant: { grant.hold() })
        let board = NSPasteboard.withUniqueName()
        defer { board.releaseGlobally() }
        board.setString("Invented note", forType: .string)
        let store = PickerStore(engine: engine, file: fixture.library, writeCitation: { content in
            board.clearContents()
            board.setString(content.text, forType: .string)
            return 1
        }, nativePasteDecision: { _, _ in IbisCopied })
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences())
        await panel.openOffscreen(on: try XCTUnwrap(NSScreen.main), app: "com.apple.TextEdit", name: "TextEdit")
        defer { panel.dismiss() }
        try await eventually { store.libraryReady && store.settled }
        store.keepOpen = true
        store.type("lanterns")
        try await eventually { store.settled && store.highlight != nil }
        store.add()
        try await eventually { store.settled && store.keepOpen && store.added.count == 1 && store.canRun(.deliver) }
        let item = try XCTUnwrap(store.added.first?.row.id)
        for action in ["details", "search", "leave", "format"] {
            let ticket = try XCTUnwrap(store.screen?.preview?.ticket)
            if action == "details" { store.openCitationDetails() }
            try await grant.press(store) {
                switch action {
                case "details":
                    XCTAssertTrue(store.editingInPopover)
                    XCTAssertTrue(store.escape())
                    XCTAssertNil(store.editingTarget)
                case "search":
                    let search = NSTextField()
                    store.searchField = search
                    withExtendedLifetime(search) {
                        XCTAssertTrue(store.escape(returningToSearch: true))
                    }
                case "leave":
                    panel.windowDidResignKey(Notification(name: NSWindow.didResignKeyNotification))
                default:
                    store.openFormatMenu()
                    XCTAssertTrue(store.formatMenuOpen)
                }
                XCTAssertTrue(store.isDelivering)
                if store.isDelivering {
                    let drag = store.citationDrag(item: item, revision: store.state?.revision)
                    XCTAssertTrue(drag.registeredTypeIdentifiers.isEmpty)
                }
            }
            store.closeFormatMenu()
            XCTAssertEqual(board.string(forType: .string), "Invented note", action)
            XCTAssertEqual(store.engineNotice?.text, PickerWords.text(.deliveryStopped), action)
            XCTAssertNotEqual(store.screen?.preview?.ticket, ticket, action)
            XCTAssertEqual(store.added.first?.row.id, item)
        }
        store.run(.undo)
        try await eventually { store.settled && store.added.isEmpty }
    }

    @MainActor
    func testQuickLookAndThePDFWindowBelongToThePicker() throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let pdf = PreviewNativeWindow(contentRect: .zero, styleMask: [.titled], backing: .buffered, defer: true)
        XCTAssertTrue(PickerPanel.companion(pdf, quickLook: false))
        XCTAssertTrue(PickerPanel.companion(nil, quickLook: true))
        XCTAssertFalse(PickerPanel.companion(nil, quickLook: false))
    }

    @MainActor
    func testPushedSearchResultsWhileTheGrantWaitsKeepTheAcceptedPlaceholder() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let grant = Grant()
        let engine = EngineClient(binary: fixture.binary, configuration: fixture.configuration, beforeGrant: { grant.hold() })
        var written: [String] = []
        let store = PickerStore(engine: engine, file: fixture.library, writeCitation: { content in
            written.append(content.text)
            return 1
        }, nativePasteDecision: { _, _ in IbisCopied })
        store.present(app: fixture.opening.app)
        defer { store.dismiss() }
        try await eventually { store.libraryReady && store.settled }
        store.type("lanterns zzqxv")
        try await eventually { store.settled }
        XCTAssertTrue(store.run(.actions))
        try await eventually { store.settled && store.inPalette }
        store.type("placeholder")
        try await eventually { store.settled && store.state?.palette?.action == .leavePlaceholder }
        try await grant.press(store, runAction: true) {
            // Reproduce the next passive reply while the writer is waiting for approval.
            let state = try XCTUnwrap(store.state)
            let data = try JSONEncoder().encode(state)
            var reply = try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [String: Any])
            reply["deliver"] = nil
            reply["revision"] = state.revision + 1
            let next = try JSONDecoder().decode(PickerState.self, from: JSONSerialization.data(withJSONObject: reply))
            engine.pickerChanges.continuation.yield(Change(epoch: 1, event: .picker(state: next),
                                                          revision: next.revision, sequence: 1, session: nil))
            try await eventually { store.state?.revision == next.revision && store.state?.deliver == nil }
        }
        XCTAssertEqual(written, ["[cite: lanterns zzqxv]"])
    }

    @MainActor
    func testTypingWhileTheGrantWaitsKeepsThePressedCitation() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let grant = Grant()
        let engine = EngineClient(binary: fixture.binary, configuration: fixture.configuration, beforeGrant: { grant.hold() })
        var written: [String] = []
        let store = PickerStore(engine: engine, file: fixture.library, writeCitation: { content in
            written.append(content.text)
            return 1
        }, nativePasteDecision: { _, _ in IbisCopied })
        store.present(app: fixture.opening.app)
        defer { store.dismiss() }
        try await eventually { store.libraryReady && store.settled }
        store.type("lanterns")
        try await eventually { store.settled && store.canRun(.deliver) }
        let text = try XCTUnwrap(store.screen?.preview?.text)
        try await grant.press(store) {
            store.panelKeyChanged(false)
            store.type("bridges")
        }
        XCTAssertEqual(written, [text])
    }

    @MainActor
    func testWordChecksTheSummonBeforeHandingOverAndFinishesAfterwards() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let word = "com.microsoft.Word"
        for before in [true, false] {
            let fixture = try Fixture()
            try fixture.identifyDaemon()
            let grant = Grant()
            weak var picker: PickerPanel?
            var finished: DeliveryEffect?
            var checkedFront = false
            let engine = EngineClient(binary: fixture.binary, configuration: fixture.configuration, frontApp: {
                checkedFront = true
                XCTAssertEqual(picker?.pickerIsOpen, false)
                if before { picker?.store.present(app: "com.apple.TextEdit") }
                return word
            }, insertWord: { _, _ in
                XCTAssertFalse(before)
                DispatchQueue.main.sync { picker?.store.present(app: "com.apple.TextEdit") }
                return .written(edited: 0, stale: nil)
            }, beforeGrant: { grant.hold() })
            let store = PickerStore(engine: engine, file: fixture.library, writeCitation: { _ in
                XCTFail("A Word grant never falls back to the clipboard.")
                return 0
            }, nativePasteDecision: { _, _ in IbisPasted })
            let panel = PickerPanel(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences())
            picker = panel
            store.didReceiveDelivery = { _, effect in finished = effect }
            await panel.openOffscreen(on: try XCTUnwrap(NSScreen.main), app: word, name: "Word")
            defer { panel.dismiss(); store.dismiss() }
            try await eventually { store.libraryReady && store.settled }
            store.useFormatOnce("apa")
            store.type("lanterns")
            try await eventually { store.settled && store.canRun(.deliver) }
            try await grant.press(store) {}
            try await eventually { store.settled && store.libraryReady }
            XCTAssertTrue(checkedFront)
            XCTAssertEqual(finished, before ? nil : .wordInserted)
        }
    }

    @MainActor
    func testRecordingRowCopiesTheChosenTimeOrTheOriginalLink() async throws {
        let fixture = try Fixture()
        let original = "https://www.youtube.com/watch?v=coast&list=sea&t=9s#notes"
        let records = #"[{"id":"coast","title":"Coastcast","type":"broadcast","URL":"\#(original)"}]"#
        try Data(records.utf8).write(to: fixture.library)
        try fixture.identifyDaemon()
        let board = NSPasteboard.withUniqueName()
        defer { board.releaseGlobally() }
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.beginRowCopy = {
            return { content in
                board.clearContents()
                return board.setString(content.text, forType: .string)
            }
        }
        store.present(app: fixture.opening.app)
        defer { store.dismiss() }
        try await eventually { store.libraryReady && store.settled }
        store.type("Coastcast 12:34")
        try await eventually { store.settled && store.highlight != nil }
        let item = try XCTUnwrap(store.highlight)
        let citation = try XCTUnwrap(store.screen?.preview?.text)
        let timed = "https://www.youtube.com/watch?v=coast&t=754s"
        for (action, expected) in [(PickerRowAction.copyAtTimestamp, timed), (.copyLink, original)] {
            board.clearContents()
            store.send(.rowAction(action: action, item: item))
            try await eventually { store.settled && board.string(forType: .string) != nil }
            XCTAssertEqual(board.string(forType: .string), expected)
            XCTAssertEqual(store.screen?.preview?.text, citation)
        }
    }

    @MainActor
    func testRowCopyHonorsEscapeAndALaterClipboardChange() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let grant = Grant()
        let engine = EngineClient(binary: fixture.binary, configuration: fixture.configuration, beforeGrant: { grant.hold() })
        let board = NSPasteboard.withUniqueName()
        defer { board.releaseGlobally() }
        let store = PickerStore(engine: engine, file: fixture.library)
        store.beginRowCopy = {
            let count = board.changeCount
            return { content in
                guard board.changeCount == count else { return false }
                board.clearContents()
                return board.setString(content.text, forType: .string)
            }
        }
        store.present(app: fixture.opening.app)
        defer { store.dismiss() }
        try await eventually { store.libraryReady && store.settled }
        store.type("lanterns")
        try await eventually { store.settled && store.highlight != nil }
        let item = try XCTUnwrap(store.highlight)
        let citation = try XCTUnwrap(store.screen?.preview?.text)
        for (action, text) in [(PickerRowAction.copyCitation, citation), (.copyKey, "vale2024lanterns")] {
            board.clearContents()
            board.setString("Invented note", forType: .string)
            for expected in ["Invented note", "More notes", text] {
                store.send(.rowAction(action: action, item: item))
                try await eventually { grant.arrived.wait(timeout: .now()) == .success }
                if expected == "Invented note" {
                    store.keyboardHelpOpen = true
                    XCTAssertTrue(store.escape())
                } else if expected == "More notes" {
                    board.clearContents()
                    board.setString(expected, forType: .string)
                }
                grant.release.signal()
                try await eventually { store.settled }
                XCTAssertEqual(board.string(forType: .string), expected)
            }
        }
    }

    @MainActor
    func testCompositionCancelsQueuedReturnAndTheNextPressWritesOnce() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        var writes = 0
        let store = PickerStore(engine: fixture.client(), file: fixture.library, writeCitation: { _ in
            writes += 1
            return 1
        }, nativePasteDecision: { _, _ in IbisCopied })
        store.present(app: "com.apple.TextEdit", name: "TextEdit")
        defer { store.dismiss() }
        try await eventually { store.libraryReady && store.settled }
        store.type("lanterns")
        store.deliver(runAction: true)
        store.composingSearch()
        try await eventually { store.settled }
        XCTAssertFalse(store.returnPending)
        XCTAssertEqual(writes, 0)
        store.deliver(runAction: true)
        store.deliver(runAction: true)
        try await eventually { writes == 1 && !store.isDelivering }
    }

    @MainActor
    func testRowsArriveFirstAndReturnDeliversTheRowOnceItsCitationIsFormatted() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        var written: [String] = []
        let store = PickerStore(engine: fixture.client(), file: fixture.library, writeCitation: { grant in
            written.append(grant.text)
            return 1
        }, nativePasteDecision: { _, _ in IbisCopied })
        store.present(app: "com.apple.TextEdit", name: "TextEdit")
        defer { store.dismiss() }
        try await eventually { store.libraryReady && store.settled }
        // The engine sends the citation the rows left pending, unprompted.
        store.type("invented")
        try await eventually { store.settled && store.screen?.preview != nil }
        let first = try XCTUnwrap(store.screen?.preview?.text)
        let before = store.highlight
        // Return as soon as the moved row shows: it delivers that row's citation.
        store.move(1)
        try await eventually { store.highlight != before }
        store.deliver()
        try await eventually { written.count == 1 && !store.isDelivering }
        XCTAssertNotEqual(written.first, first)
        XCTAssertFalse(store.screen?.previewPending ?? false)
    }

    @MainActor
    func testAPageCorrectedBeforeItsReplyKeepsTheCorrection() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.present(app: "com.apple.TextEdit", name: "TextEdit")
        defer { store.dismiss() }
        try await eventually { store.settled && store.catalog != nil }
        store.type("north")
        try await eventually { store.settled && !store.rows.isEmpty }
        store.add()
        try await eventually { store.settled && store.added.count == 1 }
        let item = try XCTUnwrap(store.added.first?.target)
        store.changeLocator(item, value: "1")
        try await eventually { store.settled && store.entry(item)?.details.locator?.value == "1" }
        // "2" is typed, then deleted, before its reply: the field and the citation stay on "1".
        store.changeLocator(item, value: "12")
        store.changeLocator(item, value: "1")
        XCTAssertEqual(store.details(for: item).locator?.value, "1")
        try await eventually { store.settled }
        XCTAssertEqual(store.entry(item)?.details.locator?.value, "1")
        XCTAssertEqual(store.details(for: item).locator?.value, "1")
    }

    @MainActor
    func testALocatorKindChosenOnABlankValueWaitsForTheValue() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.present(app: "com.apple.TextEdit", name: "TextEdit")
        defer { store.dismiss() }
        try await eventually { store.settled && store.catalog != nil }
        store.type("north")
        try await eventually { store.settled && !store.rows.isEmpty }
        store.add()
        try await eventually { store.settled && store.added.count == 1 }
        let item = try XCTUnwrap(store.added.first?.target)
        store.chooseLocatorKind(item, .chapter)
        XCTAssertTrue(store.settled, "A kind with no value sends nothing.")
        XCTAssertEqual(store.locatorKind(for: item), .chapter)
        store.changeLocator(item, value: "3")
        try await eventually { store.settled && store.entry(item)?.details.locator?.term == .chapter }
        XCTAssertEqual(store.entry(item)?.details.locator?.value, "3")
    }

    @MainActor
    func testOneTimeFormatStaysWithTheDraftUntilStartOver() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.present(app: "com.apple.TextEdit", name: "TextEdit")
        defer { store.dismiss() }
        try await eventually { store.canRun(.deliver) && store.settled }
        let initial = store.state?.format
        store.type("north 417")
        store.add()
        try await eventually { store.settled && store.added.count == 1 }
        store.type("north 417")
        try await eventually { store.settled }
        store.useFormatOnce("pandoc")
        try await eventually { store.settled && store.state?.format == "pandoc" }
        XCTAssertEqual(store.state?.formatHeld, true)
        XCTAssertEqual(store.added.first?.note, "p. 417")
        store.dismiss()
        store.present(app: "com.apple.TextEdit", name: "TextEdit") { (nil, "unrelated invented text", nil) }
        try await eventually { store.settled && store.resumed != nil && store.query == "unrelated invented text" }
        // What was just selected replaces an older search, and never the citation.
        XCTAssertEqual(store.deliveryTitle, PickerWords.text(.copyCitation))
        XCTAssertEqual(store.state?.format, "pandoc")
        XCTAssertEqual(store.state?.formatHeld, true)
        XCTAssertEqual(store.added.first?.note, "p. 417")
        store.startOver()
        try await eventually { store.settled && store.resumed == nil }
        XCTAssertEqual(store.state?.format, initial)
        XCTAssertEqual(store.state?.formatHeld, false)
        XCTAssertTrue(store.added.isEmpty)
    }

    @MainActor
    func testTypingReplacesTheSelectionAndPastesOnlyOverOneTheSearchShowed() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library) { _, _ in IbisPasted }
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences())
        panel.pinned = ("com.apple.TextEdit", "TextEdit", NSScreen.main)
        panel.summon()
        defer { panel.dismiss() }
        let seed = "North Quay"
        store.present(app: "com.apple.TextEdit", name: "TextEdit", pid: 42) { (nil, seed, nil) }
        try await eventually { panel.isVisible && panel.searchField != nil }
        let search = try XCTUnwrap(panel.searchField)
        try await eventually {
            store.settled && store.query == seed && search.currentEditor()?.selectedRange.length == seed.utf16.count
        }
        try send("b", key: 11, to: panel)
        try await eventually { store.settled && store.query == "b" && store.state?.querySelected == false }
        XCTAssertNotEqual(store.deliveryTitle, PickerWords.text(.copyCitation), "the search showed the selection")
        store.dismiss()
        store.present(app: "com.apple.TextEdit", name: "TextEdit", pid: 42)
        try await eventually { store.settled && store.query == "b" }
        store.startOver()
        try await eventually { store.settled && store.query.isEmpty }

        store.dismiss()
        store.present(app: "com.apple.TextEdit", name: "TextEdit", pid: 42) { (nil, seed, nil) }
        try await eventually { store.settled && store.query == seed }
        store.dismiss()
        store.present(app: "com.apple.TextEdit", name: "TextEdit", pid: 42)
        try await eventually { store.settled && store.query.isEmpty }

        store.dismiss()
        store.present(app: "com.apple.TextEdit", name: "TextEdit", pid: 42) { (nil, seed, nil) }
        store.type("bridges")
        try await eventually { store.settled && store.query == "bridges" && store.canRun(.deliver) }
        XCTAssertEqual(store.deliveryTitle, PickerWords.text(.copyCitation), "typed before the search showed the selection")
    }

    @MainActor
    func testNonactivatingPanelTakesSearchAndArrowKeys() async throws {
        guard CGMainDisplayID() != 0, CGSessionCopyCurrentDictionary() != nil else {
            throw XCTSkip("A WindowServer session is needed to host an AppKit panel.")
        }
        _ = NSApplication.shared
        let fixture = try Fixture()
        var records = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: fixture.library)) as? [[String: Any]])
        for index in 0..<14 {
            records.append(["id": "invented-window-\(index)", "type": "book", "title": "Invented window \(index)"])
        }
        try JSONSerialization.data(withJSONObject: records).write(to: fixture.library)
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences())
        panel.pinned = ("com.apple.TextEdit", "TextEdit", NSScreen.main)
        let owner = NSWorkspace.shared.menuBarOwningApplication?.processIdentifier
        panel.summon()
        defer { panel.dismiss() }
        XCTAssertTrue(panel.styleMask.contains(.nonactivatingPanel))
        XCTAssertTrue(panel.styleMask.contains(.resizable))
        XCTAssertTrue(panel.canBecomeKey)
        XCTAssertFalse(panel.canBecomeMain)
        XCTAssertEqual(NSWorkspace.shared.menuBarOwningApplication?.processIdentifier, owner)
        try await panel.waitForFocus("search takes the keyboard when the panel opens") {
            panel.isVisible && panel.searchField?.hasFocus == true
        }
        try await eventually {
            store.settled && abs(panel.frame.height - store.heightLimit) <= 1
        }
        let openingFrame = panel.frame
        let resultsHeight = store.heightLimit
        let search = try XCTUnwrap(panel.searchField)
        let defaultFont = try XCTUnwrap(search.font).pointSize
        XCTAssertEqual(defaultFont, PickerScale(.default).searchFont.pointSize)
        func searchPosition() -> CGPoint {
            let rect = panel.convertToScreen(search.convert(search.bounds, to: nil))
            return CGPoint(x: rect.minX, y: rect.midY)
        }
        let openingSearch = searchPosition()
        var frames: [(CGRect, CGPoint)] = []
        let sampler = Task { @MainActor in
            while !Task.isCancelled {
                frames.append((panel.frame, searchPosition()))
                try? await Task.sleep(for: .milliseconds(6))
            }
        }
        defer { sampler.cancel() }
        store.type("invented")
        try await eventually {
            store.settled && store.canRun(.deliver) && store.rows.count == 16
                && abs(panel.frame.height - resultsHeight) < 1
        }
        XCTAssertTrue(search.hasFocus)
        XCTAssertEqual(search.accessibilityLabel(), "Search references")
        XCTAssertEqual(panel.frame.width, openingFrame.width)
        XCTAssertEqual(panel.frame.maxY, openingFrame.maxY, accuracy: 1)

        // Down moves the highlight; ⇧↩ adds it and clears the search for the next one.
        let first = store.highlight
        try send("\u{f701}", key: 125, to: panel) // Down
        try await eventually { store.settled && store.highlight != first }
        let added = try XCTUnwrap(store.highlight)
        try send("\r", key: 36, flags: [.shift], to: panel)
        try await eventually { store.settled && store.added.map(\.row.id) == [added] && store.query.isEmpty }
        XCTAssertTrue(search.hasFocus)

        // ⌘L opens the page field for the citation; Escape closes it.
        try send("l", key: 37, flags: [.command], to: panel)
        XCTAssertEqual(store.editing, added)
        try send("\u{1b}", key: 53, to: panel)
        XCTAssertNil(store.editing)

        // Backspace on an empty search removes the last reference.
        store.clearSearch()
        try await eventually { store.settled && store.anchors[.citation] != nil && store.isAdded(added) }
        try send("\u{7f}", key: 51, to: panel)
        try await eventually { store.settled && store.added.isEmpty }
        XCTAssertEqual(store.engineNotice?.kind, .undo, "The notice says what left and how to undo it.")
        try await eventually { store.anchors[.status] != nil }
        sampler.cancel()
        XCTAssertFalse(frames.isEmpty)
        for (frame, position) in frames {
            XCTAssertEqual(frame, openingFrame)
            XCTAssertEqual(position.x, openingSearch.x, accuracy: 0.5)
            XCTAssertEqual(position.y, openingSearch.y, accuracy: 0.5)
        }

        // ⌘= steps through the saved sizes and stops at the largest.
        for _ in 0..<3 {
            try send("=", key: 24, flags: [.command], to: panel)
        }
        XCTAssertEqual(store.textSize, .larger)
        try await eventually { (panel.searchField?.font?.pointSize ?? 0) > defaultFont }
        let screen = try XCTUnwrap(panel.screen)
        XCTAssertTrue(screen.visibleFrame.insetBy(dx: -1, dy: -1).contains(panel.frame))
        XCTAssertEqual(panel.frame.width, openingFrame.width)

        store.type("invented")
        try await eventually { store.settled && store.rows.count == 16 }
        XCTAssertEqual(panel.frame.width, openingFrame.width)
        store.showNumbers(true)
        let layout = store.resultsLayout
        let target = try XCTUnwrap(layout.visibleRows.first)
        XCTAssertEqual(layout.number(for: target), 1)
        XCTAssertTrue(store.selectNumber(1))
        try await eventually { store.settled && store.highlight == target }

        try send("\u{1b}", key: 53, to: panel) // Clears the field.
        try send("\u{1b}", key: 53, to: panel) // Closes the picker.
        try await eventually { !panel.isVisible }
    }

    @MainActor
    func testDensePickerFitsShortDisplayAndRevealsArrowSelection() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else {
            throw XCTSkip("A WindowServer session is needed to lay out an AppKit panel.")
        }
        _ = NSApplication.shared
        let fixture = try Fixture()
        let records: [[String: Any]] = (0..<24).map { index in
            [
                "id": "invented-\(index)", "citation-key": "invented\(index)", "type": "article-journal",
                "title": "Invented reference \(index)", "container-title": "Invented Journal",
                "author": [["family": "Vale", "given": "Mira"], ["family": "Lin", "given": "Jo"]],
                "issued": ["date-parts": [[2024]]],
            ]
        }
        try JSONSerialization.data(withJSONObject: records).write(to: fixture.library)
        try fixture.identifyDaemon()
        let engine = fixture.client()
        _ = try await engine.setPreference(.density, .choice(Density.small))
        _ = try await engine.setPreference(.textSize, .choice(TextSize.larger))
        let store = PickerStore(engine: engine, file: fixture.library)
        store.pinnedDestination = ("Invented Writer", IbisCopyOnly)
        let display = try XCTUnwrap(NSScreen.main)
        let visible = display.visibleFrame
        // Fit two complete rows with the Larger footer while still capping the picker below its normal height.
        let shortHeight: CGFloat = 376
        let short = CGRect(x: visible.minX, y: visible.maxY - shortHeight, width: visible.width, height: shortHeight)
        let panel = PickerPanel(store: store, chooseLibrary: { _ in },
                                defaults: MemoryPreferences(), visibleFrame: { _ in short })
        panel.pinned = ("com.apple.TextEdit", "TextEdit", display)
        defer { panel.dismiss(forDelivery: true) }
        panel.summon()
        try await eventually { store.settled && store.textSize == .larger }
        store.type("invented")
        try await eventually {
            store.settled && store.rows.count == records.count && !store.resultsLayout.visibleRows.isEmpty
                && abs(panel.frame.height - store.heightLimit) <= 1
        }
        XCTAssertTrue(short.insetBy(dx: -1, dy: -1).contains(panel.frame))
        let searchField = try XCTUnwrap(panel.searchField)
        XCTAssertTrue(searchField.hasFocus)
        XCTAssertFalse(store.hasNotice, store.engineNotice?.text ?? store.clientProblem ?? "")
        let layout = store.resultsLayout
        let numbered = try XCTUnwrap(layout.visibleRows.last)
        XCTAssertTrue(store.selectNumber(try XCTUnwrap(layout.number(for: numbered))))
        try await eventually { store.settled }
        XCTAssertFalse(store.selectNumber(9), "A clipped row has no Command-9 action.")

        let last = try XCTUnwrap(store.rows.last?.id)
        for _ in store.rows.dropFirst() {
            try send("\u{f701}", key: 125, to: panel)
        }
        try await eventually { store.settled && store.highlight == last }
        let bottom = store.navigationLayout
        XCTAssertTrue(bottom.visibleRows.contains(last))
        XCTAssertGreaterThan(bottom.offset, 0)
        XCTAssertLessThanOrEqual(bottom.offset, bottom.maximumOffset)

        let penultimate = try XCTUnwrap(store.rows.dropLast().last?.id)
        XCTAssertTrue(bottom.visibleRows.contains(penultimate))
        try send("\u{f700}", key: 126, to: panel)
        try await eventually { store.settled && store.highlight == penultimate }
        XCTAssertEqual(store.navigationLayout.visibleRows, bottom.visibleRows)
        XCTAssertEqual(store.navigationLayout.offset, bottom.offset, "Moving within the viewport keeps its scroll position.")

        let first = try XCTUnwrap(store.rows.first?.id)
        for _ in store.rows.dropLast(2) {
            try send("\u{f700}", key: 126, to: panel)
        }
        try await eventually { store.settled && store.highlight == first }
        let top = store.navigationLayout
        XCTAssertTrue(top.visibleRows.contains(first))
        XCTAssertLessThan(top.offset, bottom.offset)
        XCTAssertTrue(searchField.hasFocus)

        store.type("zzqxv")
        try await eventually { store.settled && store.screen?.lookupLine != nil }
        store.type("invented")
        try await eventually { store.settled && store.rows.count == records.count }
        XCTAssertEqual(store.navigationLayout.offset, 0, "Results start at the top after a search with no matches.")
    }

    @MainActor
    func testCitationShelfTakesKeyboardEditsWithoutDelivering() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library, writeCitation: { _ in
            XCTFail("Return on a chosen reference edits its details.")
            return 0
        })
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences())
        panel.pinned = ("com.apple.TextEdit", "TextEdit", NSScreen.main)
        panel.summon()
        defer { panel.dismiss(forDelivery: true) }
        try await panel.waitForFocus("Search is ready") { store.settled && panel.searchField?.hasFocus == true }
        for (index, query) in ["north", "bridges"].enumerated() {
            store.type(query)
            store.add()
            try await eventually { store.settled && store.added.count == index + 1 }
        }
        store.clearSearch()
        try await eventually {
            store.settled && panel.searchField?.hasFocus == true
                && store.anchors[.citation] != nil && store.anchors[.results] == nil
        }
        let items = store.added.map(\.row.id)
        try send("\t", key: UInt16(kVK_Tab), to: panel)
        try await panel.waitForFocus("Tab reaches the citation shelf") { panel.keyboardFocus?.wrappedValue == .citation }
        let command = try XCTUnwrap(store.key(for: .citationDetails))
        XCTAssertEqual(command.key, "i")
        XCTAssertEqual(command.modifiers, .command)
        try send("i", key: UInt16(kVK_ANSI_I), flags: .command, to: panel)
        // The references open inside the picker and take the arrows.
        try await eventually { store.citationDetailsOpen && store.anchors[.emptyBody] != nil }
        let shelf: NSWindow = panel
        try send("\u{f703}", key: UInt16(kVK_RightArrow), flags: .option, to: shelf)
        try await eventually(details: "Option–Right reorders the focused shelf reference", observed: shelf.focusSnapshot) {
            store.settled && store.added.map(\.row.id) == Array(items.reversed())
        }
        let enter = try keyEvent("\r", key: UInt16(kVK_Return), flags: [], to: shelf)
        if !shelf.performKeyEquivalent(with: enter) { shelf.sendEvent(enter) }
        try await eventually(details: "Return edits the focused shelf reference",
                             observed: "\(shelf.focusSnapshot), editing \(store.editing?.key ?? "none"), locator focused \(store.locatorField?.hasFocus ?? false)") {
            store.editing == items[0] && store.locatorField?.hasFocus == true
        }
        XCTAssertTrue(store.editingInPopover)
        XCTAssertTrue(store.citationDetailsOpen, "The reference list stays open behind the editor.")
        let detailWindow = try XCTUnwrap(store.locatorField?.window)
        XCTAssertFalse(detailWindow === panel)
        try send("4", key: UInt16(kVK_ANSI_4), to: detailWindow)
        try await eventually(details: "Typing updates the focused locator draft", observed: detailWindow.focusSnapshot) {
            store.details(for: items[0]).locator?.value == "4"
        }
        try send("\r", key: UInt16(kVK_Return), flags: [.option], to: detailWindow)
        try await eventually(details: "Option–Return applies the locator and keeps the reference list open",
                             observed: panel.keyboardSnapshot) {
            store.editing == nil && store.citationDetailsOpen && store.entry(items[0])?.details.locator?.value == "4"
        }
        try send("\u{1b}", key: UInt16(kVK_Escape), to: panel)
        try await panel.waitForFocus("Escape from the references returns to search") {
            !store.citationDetailsOpen && panel.searchField?.hasFocus == true
        }
        try await panel.focus(.actions)
        try send("s", key: UInt16(kVK_ANSI_S), to: panel)
        try await panel.waitForFocus("Typing from the footer returns to search") {
            panel.searchField?.hasFocus == true && store.query == "s"
        }
    }

    @MainActor
    func testShiftTabMovesFromSearchToTheFooterAndEscapeReturns() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.pinnedDestination = ("TextEdit", IbisPasted)
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences())
        panel.pinned = ("com.apple.TextEdit", "TextEdit", NSScreen.main)
        panel.summon()
        defer { panel.dismiss() }
        try await eventually { store.libraryReady && store.settled }
        let search = try XCTUnwrap(panel.searchField)
        let trail = FocusTrail.record(panel)
        defer { trail.stop(panel) }
        store.type("north")
        try await eventually { store.settled && store.canRun(.deliver) && store.anchors[.actions] != nil }
        try await panel.waitForFocus("search keeps the keyboard while typing") { search.hasFocus }

        store.type("north lib:")
        try await eventually { store.settled && !store.scopeSuggestions.isEmpty }
        let scope = try XCTUnwrap(store.scopeSuggestions.first)
        try send("\t", key: UInt16(kVK_Tab), to: panel)
        try await panel.waitForFocus("Tab reaches the library") {
            panel.keyboardFocus?.wrappedValue == .completeScope(scope.query) && !search.hasFocus
        }
        try send("\u{1b}", key: UInt16(kVK_Escape), to: panel)
        try await panel.waitForFocus("Escape returns to search") { search.hasFocus }
        XCTAssertEqual(store.query, "north lib:")
        try send("\t", key: UInt16(kVK_Tab), to: panel)
        try await panel.waitForFocus("Tab reaches it again") { !search.hasFocus }
        try send("\r", key: UInt16(kVK_Return), to: panel)
        try await eventually { store.settled && store.query == scope.query }
        XCTAssertTrue(store.scopeSuggestions.isEmpty)
        store.type("north")
        try await eventually { store.settled && store.canRun(.deliver) }

        // ⌘K lists the command with the key the engine gives it.
        let footer = try XCTUnwrap(store.key(for: .focusFooter))
        XCTAssertEqual(footer.key, "\t")
        XCTAssertEqual(footer.modifiers, [.shift])

        func shiftTab() throws { try send("\u{19}", key: UInt16(kVK_Tab), flags: [.shift], to: panel) }
        try shiftTab()
        try await panel.waitForFocus("Shift-Tab moves from search to the last footer control") {
            panel.keyboardFocus?.wrappedValue == .delivery && !search.hasFocus
        }
        XCTAssertEqual(store.query, "north")
        XCTAssertTrue(store.added.isEmpty)
        XCTAssertFalse(store.canRun(.focusFooter), "Only search moves to the footer.")
        let tab = try keyEvent("\t", key: UInt16(kVK_Tab), flags: [], to: panel)
        let backTab = try keyEvent("\u{19}", key: UInt16(kVK_Tab), flags: [.shift], to: panel)
        let enter = try keyEvent("\r", key: UInt16(kVK_Return), flags: [], to: panel)
        XCTAssertFalse(panel.routeKey(tab), "The focused control gets Tab for navigation.")
        XCTAssertFalse(panel.routeKey(backTab), "The focused control gets Shift-Tab for navigation.")
        XCTAssertFalse(panel.routeKey(enter), "The focused control gets Return.")

        try shiftTab()
        try await panel.waitForFocus("Shift-Tab moves from delivery to Actions") {
            panel.keyboardFocus?.wrappedValue == .actions && !search.hasFocus
        }

        try shiftTab()
        try await panel.waitForFocus("Shift-Tab moves back from Actions to Format") {
            panel.keyboardFocus?.wrappedValue == .format && !search.hasFocus
        }
        try send("\t", key: UInt16(kVK_Tab), to: panel)
        try await panel.waitForFocus("Tab moves from Format to Actions") {
            panel.keyboardFocus?.wrappedValue == .actions && !search.hasFocus
        }
        try send("\t", key: UInt16(kVK_Tab), to: panel)
        try await panel.waitForFocus("Tab moves from Actions to the delivery") {
            panel.keyboardFocus?.wrappedValue == .delivery && !search.hasFocus
        }

        try send("\u{1b}", key: UInt16(kVK_Escape), to: panel)
        XCTAssertTrue(search.hasFocus, "Escape from a footer control returns to search.")
        XCTAssertTrue(panel.pickerIsOpen)
        XCTAssertEqual(store.query, "north")

        try send("F", key: UInt16(kVK_ANSI_F), flags: [.command, .shift], to: panel)
        try await panel.waitForFocus("the search field stays in the picker when format mode opens") {
            store.formatMenuOpen && search.hasFocus && search.stringValue.isEmpty
        }
        store.searchInput("chicago")
        let mode = try XCTUnwrap(store.formatMode)
        try await eventually { mode.preview?.citation != nil && search.stringValue == "chicago" }
        let formats = try XCTUnwrap(mode.menu).groups.flatMap(\.formats)
        let first = try XCTUnwrap(formats.first)
        let second = try XCTUnwrap(formats.dropFirst().first)
        let firstCitation = try XCTUnwrap(mode.preview?.citation?.text)
        XCTAssertEqual(mode.selection, first.id)

        try send("\u{f701}", key: UInt16(kVK_DownArrow), to: panel)
        try await eventually { mode.selection == second.id && mode.preview?.sample != nil }
        XCTAssertNotEqual(mode.preview?.citation?.text, firstCitation)
        XCTAssertTrue(search.hasFocus)
        store.searchInput("chicag")
        try await eventually { mode.menu?.preferredSelection == second.id && mode.selection == second.id }
        try send("\u{f700}", key: UInt16(kVK_UpArrow), to: panel)
        try await eventually { mode.selection == first.id && mode.preview?.citation?.text == firstCitation }
        XCTAssertEqual(store.query, "north")
        try send("\u{1b}", key: UInt16(kVK_Escape), to: panel)
        try await panel.waitForFocus("Escape closes the format chooser and restores search") {
            !store.formatMenuOpen && search.hasFocus
        }
        XCTAssertEqual(store.query, "north")

        try send("\u{1b}", key: UInt16(kVK_Escape), to: panel)
        try await eventually { store.settled && store.query.isEmpty }

        store.type("north")
        try await eventually { store.settled && store.canRun(.deliver) }
        try send("\r", key: UInt16(kVK_Return), flags: [.shift], to: panel)
        try await eventually { store.settled && store.added.count == 1 }
        XCTAssertTrue(search.hasFocus, "⇧↩ in search adds the highlighted reference.")
        try await eventually { store.query.isEmpty }

        try shiftTab()
        try await panel.waitForFocus("Shift-Tab moves to delivery after an addition") {
            panel.keyboardFocus?.wrappedValue == .delivery && !search.hasFocus
        }
        try send("\u{1b}", key: UInt16(kVK_Escape), to: panel)
        XCTAssertTrue(search.hasFocus)
        XCTAssertTrue(panel.pickerIsOpen)
        // Adding cleared the search, so the next Escape closes, and the citation stays.
        try send("\u{1b}", key: UInt16(kVK_Escape), to: panel)
        XCTAssertFalse(panel.pickerIsOpen)
        XCTAssertEqual(store.added.count, 1)
    }

    @MainActor
    func testAnAddRightAfterAMoveAddsTheRowMovedTo() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        defer { store.dismiss() }
        store.present(app: "com.example.invented-writer")
        try await eventually { store.settled && store.libraryReady }
        store.type("invented")
        try await eventually { store.settled && store.references.count > 1 }
        let second = store.references[1].id
        // ↓ then ⇧↩ before the engine answers the move.
        store.move(1)
        store.add()
        // Typing back to the same words still starts the next search.
        store.type("invent")
        store.type("invented")
        try await eventually { store.settled && !store.added.isEmpty }
        XCTAssertEqual(store.query, "invented")
        XCTAssertEqual(store.added.map(\.row.id), [second])
        // Adding the same reference again never takes it out.
        store.type("invented")
        try await eventually { store.settled && store.references.count > 1 }
        store.highlight(second)
        store.add()
        try await eventually { store.settled && store.query.isEmpty }
        XCTAssertEqual(store.added.map(\.row.id), [second])
    }

    @MainActor
    func testReloadKeepsTheFooterAndHandsTheKeyboardToSearch() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library, writeCitation: { _ in
            XCTFail("A reload must not deliver.")
            return 0
        })
        store.pinnedDestination = ("TextEdit", IbisPasted)
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences())
        panel.pinned = ("com.apple.TextEdit", "TextEdit", NSScreen.main)
        panel.summon()
        defer { panel.dismiss() }
        try await eventually { store.libraryReady && store.settled }
        store.type("north")
        try await eventually { store.settled && store.canRun(.deliver) && store.anchors[.delivery] != nil }

        let reload: [(PickerControl, () throws -> Void)] = [
            (.format, { try send("r", key: UInt16(kVK_ANSI_R), flags: [.command], to: panel) }),
            (.actions, { try send("r", key: UInt16(kVK_ANSI_R), flags: [.command], to: panel) }),
            (.delivery, {
                let problem = PickerStatus(cause: .libraryRefreshFailed, fix: .reloadLibrary, item: nil,
                                           kind: .library, occurrence: nil, subject: nil, text: "The library could not be refreshed.")
                store.actOnNotice(PickerNotice(action: .fix, actionLabel: PickerWords.text(.reload), assistantOutput: nil,
                                               command: .reload, copies: nil, dismissible: false, id: 1, kind: .problem,
                                               opening: 0, prompt: nil, remainingMs: nil,
                                               status: problem, text: problem.text))
            }),
        ]
        for (control, start) in reload {
            try await panel.focus(control)
            try await eventually { abs(panel.frame.height - store.heightLimit) < 1 }
            let prior = panel.frame
            let delivery = store.deliveryTitle
            let query = try XCTUnwrap(store.anchors[.query])
            try start()
            XCTAssertTrue(store.isOpening)
            XCTAssertTrue(store.isReloading)
            XCTAssertTrue(store.showsFooter)
            XCTAssertEqual(store.deliveryTitle, delivery)
            XCTAssertFalse(store.canRun(.reload))
            XCTAssertFalse(store.canRun(.format))
            XCTAssertFalse(store.canRun(.deliver))
            try await eventually {
                store.settled && store.canRun(.deliver) && abs(panel.frame.height - store.heightLimit) < 1
            }
            XCTAssertEqual(panel.frame.maxY, prior.maxY, accuracy: 1)
            XCTAssertEqual(try XCTUnwrap(store.anchors[.query]).minY, query.minY, accuracy: 0.5)
            // Search takes the keyboard during a reload, so a held Return keeps the row it was pressed on.
            XCTAssertNil(panel.keyboardFocus?.wrappedValue)
            XCTAssertEqual(panel.searchField?.hasFocus, true)
            let button = try XCTUnwrap(store.anchors[.delivery])
            XCTAssertLessThanOrEqual(button.maxY, panel.frame.height)
        }
    }

    @MainActor
    func testSearchTakesTypingBackWhenTheFocusedFooterControlLeaves() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.pinnedDestination = ("TextEdit", IbisPasted)
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences())
        panel.pinned = ("com.apple.TextEdit", "TextEdit", NSScreen.main)
        panel.summon()
        defer { panel.dismiss() }
        try await eventually { store.libraryReady && store.settled }
        let search = try XCTUnwrap(panel.searchField)
        let trail = FocusTrail.record(panel)
        defer { trail.stop(panel) }

        // A late reply can remove or disable the focused control: no match leaves no citation to deliver.
        func typed(_ query: String) async throws {
            store.type(query)
            try await eventually { store.settled && search.stringValue == query }
        }
        for control in [PickerControl.citation, .delivery] {
            try await typed("north")
            XCTAssertTrue(store.canHoldFocus(control, focused: nil))
            try await panel.focus(control)
            try await typed("zzqx")
            XCTAssertFalse(store.canHoldFocus(control, focused: control))
            try await panel.waitForFocus("search returns when \(control) leaves") { search.hasFocus }
            try send("v", key: UInt16(kVK_ANSI_V), to: panel)
            try await panel.waitForFocus("the key typed after \(control) leaves reaches search") {
                store.settled && store.query == "zzqxv"
            }

            // The control returns without taking focus back from search.
            try await typed("north")
            try await panel.waitForFocus("search holds the keyboard after \(control) returns") {
                search.hasFocus && panel.keyboardFocus?.wrappedValue == nil
            }
            try send("e", key: UInt16(kVK_ANSI_E), to: panel)
            try await panel.waitForFocus("the key typed after \(control) returns reaches search") {
                store.settled && store.query == "northe"
            }
            try await typed("")
        }
    }

    @MainActor
    func testFocusMovedOnFromALeavingControlReturnsToSearch() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.pinnedDestination = ("TextEdit", IbisPasted)
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences())
        panel.pinned = ("com.apple.TextEdit", "TextEdit", NSScreen.main)
        panel.summon()
        defer { panel.dismiss() }
        try await eventually { store.libraryReady && store.settled }
        let search = try XCTUnwrap(panel.searchField)
        let trail = FocusTrail.record(panel)
        defer { trail.stop(panel) }

        // A move from a control that is still there is the person's Tab: focus stays.
        store.type("north")
        try await eventually { store.settled && store.canHoldFocus(.citation, focused: nil) }
        try await panel.focus(.actions)
        store.keyboardFocusMoved(from: .citation)
        XCTAssertEqual(panel.keyboardFocus?.wrappedValue, .actions)
        XCTAssertFalse(search.hasFocus)

        // When the focused citation leaves, SwiftUI can move focus on to Actions by itself.
        // Search takes the keyboard back.
        store.type("zzqx")
        try await eventually { store.settled && !store.canHoldFocus(.citation, focused: .citation) }
        XCTAssertEqual(panel.keyboardFocus?.wrappedValue, .actions)
        store.keyboardFocusMoved(from: .citation)
        try await panel.waitForFocus("search returns when focus moved on from the citation that left") {
            search.hasFocus && panel.keyboardFocus?.wrappedValue == nil
        }
        try send("v", key: UInt16(kVK_ANSI_V), to: panel)
        try await eventually { store.settled && store.query == "zzqxv" }
    }

    @MainActor
    func testNoticeActionsRestoreTypingAndReturnFromKeysOrAPress() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let cases: [(PickerCommand, Bool)] = [(.dismissNotice, false), (.respondToNotice, false), (.dismissNotice, true)]
        for (command, pressed) in cases {
            let fixture = try Fixture()
            try fixture.identifyDaemon()
            var deliveries = 0
            let store = PickerStore(engine: fixture.client(), file: fixture.library, writeCitation: { _ in
                deliveries += 1
                return 1
            })
            store.pinnedDestination = ("TextEdit", IbisPasted)
            store.performNoticeOffer = { _ in }
            store.offerNotices([.restartToUpdate], completedDeliveries: 3)
            let panel = PickerPanel(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences())
            panel.pinned = ("com.apple.TextEdit", "TextEdit", NSScreen.main)
            panel.summon()
            defer { panel.dismiss() }
            let trail = FocusTrail.record(panel)
            defer { trail.stop(panel) }
            try await eventually { store.libraryReady && store.settled }
            // A staged update shows whatever is typed, so the typing comes back after the notice.
            store.type("lanter")
            try await eventually {
                store.libraryReady && store.settled && store.engineNotice?.prompt == .restartToUpdate
                    && store.anchors[.noticeAction(.respondToNotice)] != nil
                    && store.anchors[.noticeAction(.dismissNotice)] != nil
            }
            let search = try XCTUnwrap(panel.searchField)

            if pressed {
                try await panel.focus(.actions)
                // SwiftUI draws the bordered notice button itself, so press it as a click does,
                // while focus sits elsewhere.
                store.run(command)
            } else {
                // Tab in a typed search adds, so the walk starts at the citation. The message is above it.
                try await panel.waitForFocus("search has focus before Tab") { search.hasFocus }
                try await panel.focus(.citation)
                var order: [PickerControl] = [.notice(.dismissNotice)]
                if command == .respondToNotice { order.append(.notice(.respondToNotice)) }
                for control in order {
                    try send("\u{19}", key: UInt16(kVK_Tab), flags: .shift, to: panel)
                    try await panel.waitForFocus("Shift+Tab reaches \(control)") {
                        panel.keyboardFocus?.wrappedValue == control && !search.hasFocus
                    }
                }
                try send(" ", key: UInt16(kVK_Space), to: panel)
            }
            try await panel.waitForFocus("search returns after notice action \(command), pressed \(pressed)") {
                store.settled && store.engineNotice?.prompt != .restartToUpdate && search.hasFocus
            }

            try send("n", key: UInt16(kVK_ANSI_N), to: panel)
            try await eventually { store.query == "lantern" && store.settled && store.canRun(.deliver) }
            try send("\r", key: UInt16(kVK_Return), to: panel)
            try await eventually { deliveries == 1 }
        }
    }
}
