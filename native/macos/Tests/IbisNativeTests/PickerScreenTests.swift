import AppKit
import XCTest
@testable import IbisNative

@MainActor
final class PickerScreenTests: XCTestCase {
    private func menu(_ number: UInt64, _ filter: String, marked: String = "send",
                      label: String = "Send", opening: UInt64 = 1) -> PickerScene {
        let button = PickerButton(checked: nil, description: nil, id: marked, keys: [], label: label,
                                  off: nil, repeats: false, short: nil, symbol: nil)
        let group = PickerButtonGroup(buttons: [marked], label: nil)
        return PickerScene(announcement: nil, buttons: [button], citation: nil, clue: nil, count: nil,
                           empty: nil, field: .init(prompt: "Search references", set: nil, typed: 0), filters: [], footer: [],
                           format: "", formatButton: nil, hint: nil, library: nil, main: marked, marked: nil,
                           number: number, opening: opening, pane: nil,
                           panel: .menu(about: nil, filter: filter, groups: [group], marked: marked,
                                        preview: nil, title: "Commands"), peek: nil,
                           rowMenus: [], says: [], searchTools: [], searching: false, sections: [],
                           shortcuts: nil, size: .standard, stays: false, textSize: .default, tourStep: nil)
    }

    func testRefreshingSearchPromptsKeepsTheNewerMenuFilterAndOriginalQuery() throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        let store = SceneDriver(engine: fixture.client(), file: fixture.library)
        let panel = CitationWindow(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences())
        panel.assign("lanterns", selected: false)
        panel.draw(menu(1, "send"))

        // An older filter arrives while the native fields change text size.
        store.textSize = .larger
        panel.draw(menu(2, "se"))
        XCTAssertFalse(panel.acceptsMenuChoice(menu(2, "se")))
        XCTAssertTrue(panel.acceptsMenuChoice(menu(3, "send")))
        XCTAssertEqual(panel.field.stringValue, "lanterns")
        let prompt = try XCTUnwrap(panel.field.placeholderAttributedString)
        guard prompt.string == "Search references" else { return XCTFail("The search prompt was lost") }
        let font = try XCTUnwrap(prompt.attribute(.font, at: 0, effectiveRange: nil) as? NSFont)
        XCTAssertEqual(font.pointSize, PickerScale(.larger).searchFont.pointSize)
    }

    func testMenuReturnWaitsForTheExactFilterAndUsesItsDrawingOnce() {
        var key = MenuReturn()
        key.remember(menu(1, "se"), generation: 4, text: "send", clipboardGuard: 17)
        XCTAssertNil(key.drawn(menu(2, "sen"), generation: 4, text: "send", composing: false))
        XCTAssertEqual(key.drawn(menu(3, "send"), generation: 4, text: "send", composing: false),
                       PickerPress(clipboardGuard: 17, opening: 1, scene: 3, what: .button(id: "send", on: nil)))
        XCTAssertNil(key.drawn(menu(4, "send"), generation: 4, text: "send", composing: false))
    }

    func testMenuReturnNeverTransfersToAnotherChoiceOrOpening() {
        func refused(_ scene: PickerScene, generation: UInt64 = 4, text: String = "send", composing: Bool = false) {
            var key = MenuReturn()
            key.remember(menu(1, "se"), generation: 4, text: "send", clipboardGuard: nil)
            XCTAssertNil(key.drawn(scene, generation: generation, text: text, composing: composing))
            XCTAssertNil(key.drawn(menu(3, "send"), generation: 4, text: "send", composing: false))
        }
        refused(menu(2, "send", marked: "keep"))
        refused(menu(2, "send", label: "Send another file"))
        refused(menu(2, "send", opening: 2))
        refused(menu(2, "send"), generation: 5)
        refused(menu(2, "send"), text: "sender")
        refused(menu(2, "send"), composing: true)
    }

    func testFormatMenuUsesItsOwnSearchAndUndoRestoresTheOriginal() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let opened = try await engine.openWhenRead(fixture.opening)
        let first = try await engine.find("lanterns", in: opened.revision)
        try await engine.press(XCTUnwrap(first.formatButton), in: first)
        let menu = try await engine.draw(in: opened.revision, after: first.number)
        XCTAssertFalse(menu.buttons.contains { $0.id == "cite" })
        let other = try XCTUnwrap(menu.buttons.first { $0.id.hasPrefix("style-") && $0.checked == false })
        try await engine.pickerInput(PickerPressMethod.self, .init(clipboardGuard: nil, opening: opened.revision,
            scene: menu.number, what: .filter(text: other.label)))
        let filtered = try await engine.draw(in: opened.revision, after: menu.number) {
            $0.buttons.contains { $0.id == other.id } && $0.buttons.count < menu.buttons.count
        }
        XCTAssertNil(filtered.field.set)
        try await engine.press(other.id, in: filtered)
        let changed = try await engine.draw(in: opened.revision, after: filtered.number) {
            $0.panel == nil && $0.main != nil
        }
        XCTAssertNotEqual(changed.format, first.format)
        try await engine.press("undo", in: changed)
        let undone = try await engine.draw(in: opened.revision, after: changed.number) { $0.format == first.format }
        XCTAssertEqual(undone.citation?.references.first?.item, first.citation?.references.first?.item)
    }

    func testAnOldPressCannotCopyANewerSearch() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let opened = try await engine.openWhenRead(fixture.opening)
        let first = try await engine.find("lanterns", in: opened.revision)
        XCTAssertNotNil(first.main)
        let miss = try await engine.find("nonexistentwork", in: opened.revision, number: 2)
        XCTAssertNil(miss.main)
        try await engine.press("copy", in: first)
        let still = try await engine.draw(in: opened.revision, after: miss.number)
        XCTAssertNil(still.citation)
        XCTAssertNil(still.field.set)
        let found = try await engine.find("lanterns", in: opened.revision, number: 3)
        try await engine.confirmCopy(in: found)
        let sent = try await engine.draw(in: opened.revision, after: found.number) { $0.field.set?.after == 3 }
        XCTAssertNil(sent.citation)
    }

    func testCommandsAndPaperLeaveTheSearchAlone() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let opened = try await engine.openWhenRead(fixture.opening)
        let first = try await engine.find("lanterns", in: opened.revision)
        try await engine.press("cmd-Actions", in: first)
        let actions = try await engine.draw(in: opened.revision, after: first.number)
        try await engine.press("cmd-Peek", in: actions)
        let details = try await engine.draw(in: opened.revision, after: actions.number)
        let peek = try XCTUnwrap(details.peek)
        XCTAssertNil(details.panel)
        XCTAssertEqual(peek.item, first.citation?.references.first?.item)
        XCTAssertTrue(peek.paper.heading.contains("lanterns"))
        try await engine.press(peek.close, in: details)
        let back = try await engine.draw(in: opened.revision, after: details.number)
        XCTAssertEqual(first.citation, back.citation)
        XCTAssertNil(back.field.set)
    }

    func testRapidDetailEditsAndBackspacesReachTheShelf() async throws {
        let (fixture, panel) = try await pickerWindow(needsKeyboard: false)
        defer { panel.dismiss(); withExtendedLifetime(fixture) {} }
        let store = panel.store
        store.type("north, p. 12")
        try await eventually { store.settled && store.citation.first?.details.locator?.value == "12" }
        store.pressButton("details", on: .reference(reference: 0))
        try await eventually { store.scene?.panel != nil }
        let drawing = try XCTUnwrap(store.scene)
        guard case let .details(close, _, _, _, index, _) = drawing.panel else { return XCTFail("Expected Details") }
        let original = try XCTUnwrap(store.citation.first?.details)
        func edit(_ control: PickerDetailControl, _ text: String) {
            let details = PickerDetails(form: original.form,
                locator: control == .locatorValue ? Locator(term: .page, value: text) : original.locator,
                prefix: control == .prefix ? text : original.prefix, suffix: control == .suffix ? text : original.suffix)
            store.press(.details(control: control, details: details, locatorKind: .page, reference: index), on: drawing)
        }
        // Hold down Backspace and switch fields before the first reply.
        for length in (0...80).reversed() { edit(.prefix, String(repeating: "x", count: length)) }
        edit(.prefix, "see")
        edit(.locatorValue, "1")
        edit(.locatorValue, "17")
        edit(.suffix, "alsoo")
        edit(.suffix, "also")
        await store.dismissal?.value
        // Add must name the updated citation the person sees.
        try await eventually {
            let value = store.citation.first?.details
            return value?.locator?.value == "17" && value?.prefix == "see" && value?.suffix == "also"
        }
        store.pressButton(close)
        try await eventually { store.scene?.panel == nil && store.citation.first?.added == true }
        let details = try XCTUnwrap(store.citation.first?.details)
        XCTAssertEqual(details.prefix, "see")
        XCTAssertEqual(details.locator?.value, "17")
        XCTAssertEqual(details.suffix, "also")
    }

    func testCitationDetailsStayWithTheReferenceOnTheShelf() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let opened = try await engine.openWhenRead(fixture.opening)
        let first = try await engine.find("lanterns, p. 12", in: opened.revision)
        try await engine.press("details", in: first, on: .reference(reference: 0))
        let details = try await engine.draw(in: opened.revision, after: first.number)
        guard case let .details(close, _, _, locators, index, order) = details.panel else { return XCTFail("Expected Details") }
        XCTAssertTrue(locators.contains { $0.term == .page })
        XCTAssertTrue(order.contains(.locatorValue))
        let reference = try XCTUnwrap(details.citation?.references.first)
        XCTAssertEqual(reference.details.locator?.value, "12")
        let value = PickerDetails(form: nil, locator: Locator(term: .page, value: "17"), prefix: nil, suffix: nil)
        try await engine.pickerInput(PickerPressMethod.self, .init(clipboardGuard: nil, opening: opened.revision,
            scene: details.number, what: .details(control: .locatorValue, details: value, locatorKind: .page, reference: index)))
        let edited = try await engine.draw(in: opened.revision, after: details.number) {
            $0.citation?.references.first?.details.locator?.value == "17"
        }
        try await engine.press(close, in: edited)
        let shelf = try await engine.draw(in: opened.revision, after: edited.number) { $0.panel == nil && $0.main != nil }
        // Adding a typed match gives it a new occurrence ID on the shelf.
        let added = try XCTUnwrap(shelf.citation?.references.first)
        XCTAssertEqual(shelf.citation?.references.count, 1)
        XCTAssertTrue(added.added)
        XCTAssertEqual(added.item, reference.item)
        XCTAssertEqual(added.details.locator?.value, "17")
    }
}
