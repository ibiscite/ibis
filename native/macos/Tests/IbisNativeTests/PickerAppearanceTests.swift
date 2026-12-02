import AppKit
import CoreGraphics
import SwiftUI
import XCTest
@testable import IbisNative

final class PickerAppearanceTests: XCTestCase {
    func testPickerTextRolesHaveAPointFloor() {
        let grid = PickerGrid(s: 0.5)
        for style in PickerGrid.TextStyle.allCases {
            XCTAssertEqual(grid.fieldFont(style).pointSize, 12, "\(style)")
        }
    }

    func testSettingsQuietInkHasReadableContrastAndHierarchy() throws {
        func luminance(_ srgb: NSColor, over background: NSColor) -> CGFloat {
            let alpha = srgb.alphaComponent
            func composite(_ ink: CGFloat, _ surface: CGFloat) -> CGFloat {
                ink * alpha + surface * (1 - alpha)
            }
            func linear(_ channel: CGFloat) -> CGFloat {
                channel <= 0.04045 ? channel / 12.92 : pow((channel + 0.055) / 1.055, 2.4)
            }
            return 0.2126 * linear(composite(srgb.redComponent, background.redComponent))
                + 0.7152 * linear(composite(srgb.greenComponent, background.greenComponent))
                + 0.0722 * linear(composite(srgb.blueComponent, background.blueComponent))
        }

        let appearances: [NSAppearance.Name] = [.aqua, .darkAqua, .accessibilityHighContrastAqua, .accessibilityHighContrastDarkAqua]
        for name in appearances {
            let appearance = try XCTUnwrap(NSAppearance(named: name))
            appearance.performAsCurrentDrawingAppearance {
                do {
                    let background = try XCTUnwrap(NSColor.controlBackgroundColor.usingColorSpace(.sRGB))
                    let surface = luminance(background, over: background)
                    func contrast(_ ink: NSColor) throws -> CGFloat {
                        let color = try XCTUnwrap(ink.usingColorSpace(.sRGB))
                        let foreground = luminance(color, over: background)
                        return (max(foreground, surface) + 0.05) / (min(foreground, surface) + 0.05)
                    }

                    let label = try contrast(NativeInk.label)
                    let quiet = try contrast(NativeInk.quiet)
                    XCTAssertLessThanOrEqual(quiet, 0.7 * label, name.rawValue)
                    XCTAssertGreaterThanOrEqual(quiet, 4.5, name.rawValue)
                } catch {
                    XCTFail("Could not resolve the colours in \(name): \(error)")
                }
            }
        }
    }

    @MainActor
    func testTitleFrameStaysSteadyWhenRowActionsAppear() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let row = PickerRow(authorCount: 0, authors: [], bylines: [], citationKey: nil,
                            cite: "fixture", dateText: nil, firstAuthor: nil, fullByline: "",
                            id: ItemRef(key: "fixture", library: "fixture"), itemType: nil,
                            journal: nil, kind: .other, kindLabel: "Reference", matchReasons: [],
                            title: "Shorelines in motion: sediment, memory and the invented coast during summer",
                            year: nil)

        func titleFrame(scale: CGFloat, hovered: Bool, selected: Bool) async throws -> CGRect {
            let grid = PickerGrid(s: scale)
            let result = ResultRow(row: row, highlighted: selected, emphasized: selected, added: false,
                                   note: nil, number: nil, density: .compact, grid: grid,
                                   marksColumns: true, actions: RowActions(toggle: {}, peek: {}))
            var frame: CGRect?
            let width = grid.width - grid.title - 20 * grid.s
            let height = 40 * scale
            // Keep the host's coordinate space the same for each state.
            let content = result.titleLine(hovered: hovered)
                .frame(width: width, height: height)
                .onPreferenceChange(AnchorFrames.self) { frame = $0[.rowTitle] }
            let window = NSWindow(contentRect: NSRect(x: -10000, y: -10000, width: width, height: height),
                                  styleMask: .borderless, backing: .buffered, defer: false)
            window.contentView = NSHostingView(rootView: content)
            window.orderBack(nil)
            defer { window.orderOut(nil) }
            window.contentView?.layoutSubtreeIfNeeded()
            try await eventually { frame != nil }
            return try XCTUnwrap(frame)
        }

        for scale in [1, 1.5] as [CGFloat] {
            let resting = try await titleFrame(scale: scale, hovered: false, selected: false)
            XCTAssertGreaterThan(resting.width, 0)
            let selected = try await titleFrame(scale: scale, hovered: false, selected: true)
            let hovered = try await titleFrame(scale: scale, hovered: true, selected: true)
            XCTAssertEqual(selected, resting)
            XCTAssertEqual(hovered, resting)
        }
    }

    @MainActor
    func testNoMatchesKeepsTheResultsBandAndFooter() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        defer { store.dismiss() }

        store.present(app: "com.example.invented-writer")
        try await eventually { store.settled && store.libraryReady }
        store.type("lantern")
        try await eventually { store.settled && store.showsList }
        let grid = PickerGrid(s: store.scale)
        let size = CGSize(width: grid.width, height: store.height(grid))
        let height = store.resultsLayout(in: size, grid: grid).viewport.height

        store.type("zzqxv")
        try await eventually { store.settled && store.screen?.empty?.kind == .noMatches }
        XCTAssertTrue(store.showsFooter)
        XCTAssertFalse(store.canRun(.deliver))
        XCTAssertEqual(store.emptyViewport(.noMatches, in: size, grid: grid), height)
    }

    @MainActor
    func testTypingWhileOpeningWithoutALibraryStartsTheChooser() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client())
        var chooserCalls = 0
        let panel = PickerPanel(store: store, chooseLibrary: { _ in chooserCalls += 1 }, useLibrary: { _ in })
        defer { withExtendedLifetime(panel) { store.dismiss() } }

        store.present(app: "com.example.invented-writer")
        store.searchInput("L")
        try await eventually { store.settled && chooserCalls == 1 }
        XCTAssertTrue(store.searchNeedsLibrary)
        XCTAssertTrue(store.query.isEmpty)
    }
}
