import AppKit
import XCTest
@testable import IbisNative

final class PeekScaleTests: XCTestCase {
    /// Search keeps the keyboard while the paper shows. One key opens it, and Tab reaches its buttons.
    @MainActor
    func testThePaperBesideTheListAnswersTheKeyboard() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        let fixture = try Fixture()
        let adjacent = fixture.binary.deletingLastPathComponent().appendingPathComponent("libpdfium.dylib")
        if ProcessInfo.processInfo.environment["IBIS_PDFIUM"]?.isEmpty != false,
           !FileManager.default.fileExists(atPath: adjacent.path) {
            throw XCTSkip("Set IBIS_PDFIUM to the pinned Mac library for the debug engine.")
        }
        _ = NSApplication.shared
        try inventedPDF(labeled: true, pages: ["Preface.", "A brass lantern."])
            .write(to: fixture.root.appendingPathComponent("atlas.pdf"))
        let library = fixture.root.appendingPathComponent("Atlas.bib")
        try """
        @book{atlas2026,
          title={An Invented Atlas}, author={Lee, Ada}, year={2026}, file={Invented atlas:atlas.pdf:application/pdf}
        }
        """.write(to: library, atomically: true, encoding: .utf8)
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: library)
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences())
        var opened: [PreviewOpenRequest] = []
        panel.openPreview = { opened.append($0) }
        panel.summon()
        defer { panel.dismiss(forDelivery: true) }
        try await panel.waitForFocus("search takes the keyboard when the panel opens") {
            panel.isKeyWindow && panel.searchField?.hasFocus == true && store.settled
        }
        store.type("Invented Atlas")
        try await eventually { store.settled && store.highlight != nil }
        store.togglePeek()
        try await eventually { panel.peek.hasReader && panel.peek.engineReader?.openKey != nil }
        XCTAssertTrue(panel.searchField?.hasFocus == true)

        func press(_ character: String, key: UInt16, flags: NSEvent.ModifierFlags = []) throws {
            let event = try XCTUnwrap(NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime,
                windowNumber: panel.windowNumber, context: nil, characters: character,
                charactersIgnoringModifiers: character, isARepeat: false, keyCode: key
            ))
            panel.sendEvent(event)
        }

        for _ in 0..<8 where !panel.peek.hasKeyboard {
            try press("\t", key: 48)
            try await Task.sleep(for: .milliseconds(60))
        }
        XCTAssertTrue(panel.peek.hasKeyboard, "Tab reaches the paper's buttons")
        XCTAssertEqual(opened.count, 0)
        try press("\r", key: 36, flags: .command)
        XCTAssertEqual(opened.count, 1, "The key opens the paper from the paper's own buttons")
        try press("\r", key: 36)
        try await eventually { opened.count == 2 }
        try press("\t", key: 48)
        try await Task.sleep(for: .milliseconds(60))
        XCTAssertTrue(panel.peek.hasKeyboard)
        try press(" ", key: 49)
        try await eventually(details: "Cite This Page cites it") {
            store.settled && store.added.first.map { store.details(for: $0.row.id).locator?.value == "i" } == true
        }
        try press("\u{1b}", key: 53)
        try await eventually { panel.searchField?.hasFocus == true }
        XCTAssertTrue(panel.isVisible)
    }

    @MainActor
    func testOpenPeekFollowsPickerSizeAndKeyboardNavigation() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else {
            throw XCTSkip("A WindowServer session is needed to lay out the picker and Peek.")
        }
        _ = NSApplication.shared
        let screen = try XCTUnwrap(NSScreen.main)
        // The display's own area, so placement and the window server agree on every machine.
        let visible = screen.visibleFrame

        for appearance in [Appearance.light, .dark] {
            try await checkPeek(appearance: appearance, screen: screen, visible: visible)
        }
    }

    /// A paper shown on a laptop never lies over the citation or its buttons.
    @MainActor
    func testThePaperLeavesTheButtonsFreeOnLaptopScreens() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else {
            throw XCTSkip("A WindowServer session is needed to lay out the picker and Peek.")
        }
        _ = NSApplication.shared
        let screen = try XCTUnwrap(NSScreen.main)
        for (width, size) in [(1280.0, TextSize.default), (1280, .larger), (1420, .default), (1470, .larger), (1512, .larger), (1000, .default)] {
            let beside = width > 1000
            let fixture = try Fixture()
            try fixture.identifyDaemon()
            let engine = fixture.client()
            _ = try await engine.setPreference(.textSize, .choice(size))
            let store = PickerStore(engine: engine, file: fixture.library)
            let visible = CGRect(x: screen.frame.minX, y: screen.visibleFrame.minY,
                                 width: width, height: min(800, screen.visibleFrame.height))
            let panel = PickerPanel(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences(), visibleFrame: { _ in visible })
            panel.pinned = ("com.apple.TextEdit", "TextEdit", screen)
            panel.summon()
            defer { panel.dismiss(forDelivery: true) }
            try await eventually { panel.isVisible && store.settled && !store.references.isEmpty }
            let list = panel.listFrame, search = try XCTUnwrap(panel.searchField)
            let searchAt = search.convert(search.bounds, to: nil).minX
            store.togglePeek()
            try await eventually(details: "The paper shows on a \(width) point screen at \(size)") {
                store.renderedPeek != nil && !panel.peek.isHidden && (!beside || panel.peek.frame.maxX == panel.frame.width)
            }
            XCTAssertEqual(panel.listFrame, list, "The list keeps its place")
            XCTAssertEqual(search.convert(search.bounds, to: nil).minX, searchAt)
            XCTAssertTrue(visible.insetBy(dx: CGFloat(LayoutTokens.pickerInset), dy: 0).contains(panel.frame),
                          "\(panel.frame) keeps its margin on \(width) points at \(size)")
            XCTAssertGreaterThanOrEqual(panel.peek.frame.width, PickerPanel.leastPane)
            if beside {
                XCTAssertGreaterThanOrEqual(panel.peek.frame.minX, PickerPanel.leastList)
                XCTAssertEqual(panel.peek.frame.height, panel.frame.height)
            } else {
                let results = store.measurements.list
                XCTAssertEqual(panel.peek.frame, CGRect(x: 0, y: panel.frame.height - results.maxY,
                                                        width: list.width, height: results.height))
            }
        }
    }

    @MainActor
    private func checkPeek(appearance: Appearance, screen: NSScreen, visible: CGRect) async throws {
        let fixture = try Fixture()
        var records = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: fixture.library))
                                    as? [[String: Any]])
        records[1]["title"] = "Invented bridges and their shadows across the eastern harbour and the tidal flats"
        try JSONSerialization.data(withJSONObject: records).write(to: fixture.library)
        try fixture.identifyDaemon()
        let engine = fixture.client()
        _ = try await engine.setPreference(.appearance, .choice(appearance))
        _ = try await engine.setPreference(.textSize, .choice(TextSize.default))
        let store = PickerStore(engine: engine, file: fixture.library)
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences(), visibleFrame: { _ in visible })
        panel.pinned = ("com.apple.TextEdit", "TextEdit", screen)
        panel.summon()
        defer { panel.dismiss(forDelivery: true) }
        try await panel.waitForFocus("search takes the keyboard when the panel opens") {
            panel.isKeyWindow && panel.searchField?.hasFocus == true && store.settled
        }
        store.type("invented")
        try await eventually { store.settled && store.references.count == 2 }

        func press(_ character: String, key: UInt16, flags: NSEvent.ModifierFlags = []) throws {
            let event = try XCTUnwrap(NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime,
                windowNumber: panel.windowNumber, context: nil, characters: character,
                charactersIgnoringModifiers: character, isARepeat: false, keyCode: key
            ))
            panel.sendEvent(event)
        }

        func enabled(_ id: PickerActionId) -> Bool? { store.state?.screen.actions.first { $0.id == id }?.enabled }

        let first = try XCTUnwrap(store.references.first?.id)
        let second = try XCTUnwrap(store.references.last?.id)
        let list = panel.frame
        let peek = panel.peek
        try press("y", key: 16, flags: .command)
        try await eventually { store.renderedPeek != nil && !peek.isHidden }

        func renderedInWindow(_ item: ItemRef) -> Bool {
            guard let row = store.peekRow, row.id == item, let preview = store.renderedPeek else { return false }
            return peek.accessibilityLabel() == "\(row.title), \(preview.heading)"
        }

        func checkFrame(size: TextSize) async throws {
            let room = max(list.minX - visible.minX, visible.maxX - list.maxX) - CGFloat(LayoutTokens.pickerInset)
            let beside = room + max(0, list.width - PickerPanel.leastList) >= PickerPanel.leastPane
            let wished = PickerPanel.leastPane * PickerScale(size).bodyPoints / PickerScale().bodyPoints
            let pane = max(PickerPanel.leastPane, min(wished, room).rounded(.down))
            try await eventually(details: "Picker and Peek keep their widths at \(size)") {
                panel.frame.width == list.width + (beside ? min(pane, room.rounded(.down)) : 0) && !peek.isHidden
            }
            XCTAssertTrue(peek.window === panel)
            XCTAssertEqual(panel.listFrame, list)
            XCTAssertEqual(peek.frame.width, beside ? pane : list.width)
            if beside { XCTAssertEqual(peek.frame.height, panel.frame.height, "What the paper says never changes the window") }
            XCTAssertTrue(visible.contains(panel.frame))
            XCTAssertEqual(peek.effectiveAppearance.bestMatch(from: [.aqua, .darkAqua]),
                           appearance == .light ? .aqua : .darkAqua)
            XCTAssertTrue(panel.isKeyWindow)
            XCTAssertTrue(panel.searchField?.hasFocus == true)
        }

        for size: TextSize in [.default, .larger, .smaller] {
            if size == .larger {
                // ⌘= steps to the next size and saves it; a second press stays at the largest.
                for _ in 0..<2 { try press("=", key: 24, flags: .command) }
                // The engine saved it: its next reply turns Larger Text off.
                try await eventually { store.settled && enabled(.largerText) == false }
                let larger = try await engine.readSettings()
                XCTAssertEqual(larger.preferences.textSize, .larger)
            } else if size == .smaller {
                let saved = try await engine.setPreference(.textSize, .choice(TextSize.smaller))
                store.applySettings(saved)
            }
            XCTAssertEqual(store.peek, first)
            XCTAssertEqual(store.textSize, size)
            try await eventually { renderedInWindow(first) }
            try await checkFrame(size: size)
            // Over the list Peek has the list's height, and a new text size lays that out a moment later.
            var (last, unchanged) = (peek.frame, 0)
            try await eventually(details: "Peek comes to rest at \(size)") {
                unchanged = peek.frame == last ? unchanged + 1 : 0
                last = peek.frame
                return unchanged >= 20
            }
            let firstPreview = try XCTUnwrap(store.renderedPeek)
            let firstHeight = peek.frame.height

            try press("\u{f701}", key: 125) // Down
            try await eventually {
                store.settled && renderedInWindow(second)
                    && store.renderedPeek != firstPreview
            }
            try await checkFrame(size: size)

            try press("\u{f700}", key: 126) // Up
            try await eventually(details: "Returning to the same Peek restores its preview and height at \(size)",
                                 observed: "\(String(describing: store.peek)); preview matches \(store.renderedPeek == firstPreview); heights \(peek.frame.height), \(firstHeight)") {
                store.settled && store.peek == first && store.renderedPeek == firstPreview && abs(peek.frame.height - firstHeight) < 1
            }
        }
        let saved = try await engine.setPreference(.density, .choice(Density.small))
        store.applySettings(saved)
        XCTAssertEqual(store.textSize, .smaller)
        try await checkFrame(size: .smaller)
        try press("0", key: 29, flags: .command)
        XCTAssertEqual(store.textSize, .default)
        try await checkFrame(size: .default)
        try await eventually { store.settled && enabled(.resetTextSize) == false }
        let reset = try await engine.readSettings()
        XCTAssertEqual(reset.preferences.textSize, .default)
    }
}
