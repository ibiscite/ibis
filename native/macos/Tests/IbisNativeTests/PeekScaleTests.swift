import AppKit
import XCTest
@testable import IbisNative

final class PeekScaleTests: XCTestCase {
    @MainActor
    func testPeekFitsOnlyThePublicationDetailsItHas() throws {
        guard CGSessionCopyCurrentDictionary() != nil else {
            throw XCTSkip("A WindowServer session is needed to lay out Peek.")
        }
        _ = NSApplication.shared
        let area = try XCTUnwrap(NSScreen.main).visibleFrame
        let anchor = CGRect(x: area.midX - 480, y: area.midY, width: 960, height: 220)
        let grid = PickerGrid(s: 1.5)
        let peek = PeekPanel()
        defer { peek.hide() }

        func height(venue: String? = nil, year: String? = nil) -> CGFloat {
            let row = PickerRow(authorCount: 1, authors: ["Mira Vale"], bylines: [], citationKey: "vale-quay",
                                cite: "fixture", dateText: year, firstAuthor: "Vale", fullByline: "Mira Vale",
                                id: ItemRef(key: "vale-quay", library: "fixture"), itemType: nil,
                                journal: venue, kind: .article, kindLabel: "Journal article", matchReasons: [],
                                title: "Invented lanterns of North Quay", year: year)
            peek.show(row, beside: anchor, grid: grid, visibleFrame: { _ in area })
            return peek.frame.height
        }

        let fullHeight = height(venue: "Invented Journal", year: "2024")
        XCTAssertEqual(height(venue: "Invented Journal"), fullHeight, accuracy: 1)
        XCTAssertEqual(height(year: "2024"), fullHeight, accuracy: 1)
        XCTAssertLessThan(height(), fullHeight - grid.rowInset)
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
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, useLibrary: { _ in }, defaults: TestDefaults(), visibleFrame: { _ in visible })
        panel.pinned = ("com.apple.TextEdit", "TextEdit", screen)
        panel.summon()
        defer { panel.dismiss(forDelivery: true) }
        try await panel.waitForFocus("search takes the keyboard when the panel opens") {
            panel.isKeyWindow && panel.searchField?.hasFocus == true && store.settled
        }
        store.type("invented")
        try await eventually { store.settled && store.rows.count == 2 }

        func press(_ character: String, key: UInt16, flags: NSEvent.ModifierFlags = []) throws {
            let event = try XCTUnwrap(NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime,
                windowNumber: panel.windowNumber, context: nil, characters: character,
                charactersIgnoringModifiers: character, isARepeat: false, keyCode: key
            ))
            panel.sendEvent(event)
        }

        func enabled(_ id: PickerActionId) -> Bool? { store.state?.screen.actions.first { $0.id == id }?.enabled }

        let first = try XCTUnwrap(store.rows.first?.id)
        let second = try XCTUnwrap(store.rows.last?.id)
        try press("y", key: 16, flags: .command)
        try await eventually {
            store.renderedPeek != nil && NSApp.windows.contains { $0 is PeekPanel && $0.isVisible }
        }
        let peek = try XCTUnwrap(NSApp.windows.first { $0 is PeekPanel && $0.isVisible })

        func checkFrame(scale: CGFloat) async throws {
            let expectedPickerWidth = min(640 * scale, visible.width * 0.9)
            let expectedPeekWidth = 336 * scale
            try await eventually(details: "\(appearance), scale \(scale): picker \(panel.frame), Peek \(peek.frame)") {
                peek.isVisible && abs(panel.frame.width - expectedPickerWidth) < 1
                    && abs(peek.frame.width - expectedPeekWidth) < 1
            }
            XCTAssertTrue(visible.contains(panel.frame))
            XCTAssertTrue(visible.contains(peek.frame))
            let expected = PanelPlacement.beside(size: peek.frame.size, anchor: panel.frame, within: visible,
                                                 direction: NSApp.userInterfaceLayoutDirection)
            let placed = "\(appearance), scale \(scale): visible \(visible), picker \(panel.frame), Peek \(peek.frame)"
                + ", Peek fits \(peek.contentView?.fittingSize ?? .zero)"
            XCTAssertEqual(peek.frame.minX, expected.minX, accuracy: 1, placed)
            XCTAssertEqual(peek.frame.minY, expected.minY, accuracy: 1, placed)
            XCTAssertEqual(peek.effectiveAppearance.bestMatch(from: [.aqua, .darkAqua]),
                           appearance == .light ? .aqua : .darkAqua)
            XCTAssertTrue(panel.isKeyWindow)
            XCTAssertTrue(panel.searchField?.hasFocus == true)
            XCTAssertFalse(peek.isKeyWindow)
        }

        var heights: [CGFloat] = []
        for scale: CGFloat in [1, 1.5, 0.85] {
            if scale == 1.5 {
                // ⌘= steps to the next size and saves it; a second press stays at the largest.
                for _ in 0..<2 { try press("=", key: 24, flags: .command) }
                // The engine saved it: its next reply turns Larger Text off.
                try await eventually { store.settled && enabled(.largerText) == false }
                let larger = try await engine.readSettings()
                XCTAssertEqual(larger.preferences.textSize, .larger)
            } else if scale == 0.85 {
                let saved = try await engine.setPreference(.textSize, .choice(TextSize.smaller))
                store.applySettings(saved)
            }
            XCTAssertEqual(store.peek, first)
            XCTAssertEqual(store.scale, scale)
            try await checkFrame(scale: scale)
            let firstHeight = peek.frame.height
            heights.append(firstHeight)

            try press("\u{f701}", key: 125) // Down
            try await eventually {
                store.settled && store.peek == second && store.renderedPeek != nil && abs(peek.frame.height - firstHeight) > 5
            }
            try await checkFrame(scale: scale)

            try press("\u{f700}", key: 126) // Up
            try await eventually {
                store.settled && store.peek == first && store.renderedPeek != nil && abs(peek.frame.height - firstHeight) < 1
            }
        }
        // System line metrics vary with point size.
        XCTAssertEqual(heights[1], heights[0] * 1.5, accuracy: heights[0] * 0.1)
        XCTAssertEqual(heights[2], heights[0] * 0.85, accuracy: heights[0] * 0.1)

        let saved = try await engine.setPreference(.density, .choice(Density.compact))
        store.applySettings(saved)
        XCTAssertEqual(store.scale, 0.85)
        try await checkFrame(scale: 0.85)
        try press("0", key: 29, flags: .command)
        XCTAssertEqual(store.scale, 1)
        try await checkFrame(scale: 1)
        try await eventually { store.settled && enabled(.resetTextSize) == false }
        let reset = try await engine.readSettings()
        XCTAssertEqual(reset.preferences.textSize, .default)
    }
}
