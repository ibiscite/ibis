import AppKit
import CoreGraphics
import SwiftUI
import XCTest
@testable import IbisNative

/// The row title's frame relative to the row.
private struct TitleFrame: PreferenceKey {
    static let defaultValue: CGRect? = nil
    static func reduce(value: inout CGRect?, nextValue: () -> CGRect?) { value = nextValue() ?? value }
}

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

        /// The title's frame from the first report. `earlyHeight` first lays the host out at another
        /// height, as can happen before a window gives its host the final size.
        func titleFrame(scale: CGFloat, hovered: Bool, selected: Bool,
                        earlyHeight: CGFloat? = nil) async throws -> CGRect {
            let grid = PickerGrid(s: scale)
            let result = ResultRow(row: row, highlighted: selected, emphasized: selected, added: false,
                                   note: nil, number: nil, density: .compact, grid: grid,
                                   marksColumns: true, actions: RowActions(toggle: {}, peek: {}))
            var frame: CGRect?
            let width = grid.width - grid.title - 20 * grid.s
            let height = 40 * scale
            // Measure from the row's own origin in the same pass, wherever the host places the row.
            let content = result.titleLine(hovered: hovered)
                .frame(width: width, height: height)
                .backgroundPreferenceValue(AnchorFrames.self) { frames in
                    GeometryReader { geometry in
                        let origin = geometry.frame(in: .global).origin
                        Color.clear.preference(key: TitleFrame.self,
                                               value: frames[.rowTitle]?.offsetBy(dx: -origin.x, dy: -origin.y))
                    }
                }
                .onPreferenceChange(TitleFrame.self) { title in
                    if frame == nil { frame = title }
                }
            let host = NSHostingView(rootView: content)
            if let earlyHeight {
                host.frame = NSRect(x: 0, y: 0, width: width, height: earlyHeight)
                host.layoutSubtreeIfNeeded()
            }
            let window = NSWindow(contentRect: NSRect(x: -10000, y: -10000, width: width, height: height),
                                  styleMask: .borderless, backing: .buffered, defer: false)
            window.contentView = host
            window.orderBack(nil)
            defer { window.orderOut(nil) }
            window.contentView?.layoutSubtreeIfNeeded()
            try await eventually { frame != nil }
            return try XCTUnwrap(frame)
        }

        for scale in [1, 1.5] as [CGFloat] {
            let resting = try await titleFrame(scale: scale, hovered: false, selected: false)
            XCTAssertGreaterThan(resting.width, 0)
            // Every layout pass measures the same title, even one made before the host's final size.
            let early = try await titleFrame(scale: scale, hovered: false, selected: false, earlyHeight: 18 * scale)
            let selected = try await titleFrame(scale: scale, hovered: false, selected: true)
            let hovered = try await titleFrame(scale: scale, hovered: true, selected: true)
            XCTAssertEqual(early, resting)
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
        XCTAssertEqual(store.height(grid), size.height, "No match keeps the picker's height")
        XCTAssertGreaterThanOrEqual(store.emptyViewport(in: size, grid: grid), height)
    }

    func testALongNoticeWrapsInsteadOfCuttingItsFix() {
        let grid = PickerGrid(s: 1)
        let short = PickerNoticeLine.height(text: "Copied.", actions: ["Turn On Pasting…"], dismiss: true, grid: grid,
                                            width: grid.width)
        XCTAssertEqual(short, grid.status)
        let long = String(repeating: "Zotero is open but not sharing its library with other apps ", count: 2)
        let wrapped = PickerNoticeLine.height(text: long, actions: ["Open Zotero Settings"], dismiss: true, grid: grid,
                                              width: grid.width)
        XCTAssertGreaterThan(wrapped, grid.status)
        XCTAssertLessThan(wrapped, 2 * grid.status)
        // A narrower panel or larger words need another line, up to three.
        let larger = PickerGrid(s: 1.5)
        let narrow = PickerNoticeLine.height(text: long, actions: ["Open Zotero Settings"], dismiss: true, grid: larger,
                                             width: 720)
        XCTAssertGreaterThan(narrow - larger.status, wrapped - grid.status)
    }

    @MainActor
    func testThePickerKeepsOneHeightWhateverItShows() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        defer { store.dismiss() }
        let grid = PickerGrid(s: 1)

        store.present(app: "com.example.invented-writer")
        try await eventually { store.settled && store.libraryReady }
        let opened = store.height(grid)
        for query in ["lantern", "invented", "zzqxv", ""] {
            store.type(query)
            try await eventually { store.settled && store.query == query }
            XCTAssertEqual(store.height(grid), opened, "Height after typing '\(query)'")
        }
    }

    @MainActor
    func testTypingWhileOpeningWithoutALibraryStartsTheChooser() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client())
        var chooserCalls = 0
        let panel = PickerPanel(store: store, chooseLibrary: { _ in chooserCalls += 1 }, useLibrary: { _ in }, defaults: TestDefaults())
        defer { withExtendedLifetime(panel) { store.dismiss() } }

        store.present(app: "com.example.invented-writer")
        store.searchInput("L")
        try await eventually { store.settled && chooserCalls == 1 }
        XCTAssertTrue(store.searchNeedsLibrary)
        XCTAssertTrue(store.query.isEmpty)
    }
}
