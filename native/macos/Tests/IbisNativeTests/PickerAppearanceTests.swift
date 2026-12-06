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
                    let card = try XCTUnwrap(NSColor.controlBackgroundColor.usingColorSpace(.sRGB))
                    let window = try XCTUnwrap(NSColor.windowBackgroundColor.usingColorSpace(.sRGB))
                    func contrast(_ ink: NSColor, over background: NSColor) throws -> CGFloat {
                        let color = try XCTUnwrap(ink.usingColorSpace(.sRGB))
                        let foreground = luminance(color, over: background)
                        let surface = luminance(background, over: background)
                        return (max(foreground, surface) + 0.05) / (min(foreground, surface) + 0.05)
                    }

                    let label = try contrast(NativeInk.label, over: card)
                    let quiet = try contrast(NativeInk.quiet, over: card)
                    XCTAssertLessThanOrEqual(quiet, 0.7 * label, name.rawValue)
                    XCTAssertGreaterThanOrEqual(quiet, 4.5, name.rawValue)
                    XCTAssertGreaterThanOrEqual(try contrast(NativeInk.quiet, over: window), 4.5, name.rawValue)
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
        func titleFrame(scale: CGFloat, selected: Bool,
                        earlyHeight: CGFloat? = nil) async throws -> CGRect {
            let grid = PickerGrid(s: scale)
            let result = ResultRow(row: row, highlighted: selected, emphasized: selected, added: false,
                                   note: nil, number: nil, density: .compact, grid: grid,
                                   marksColumns: true, actions: RowActions(toggle: {}, peek: {}))
            var frame: CGRect?
            let width = grid.width - grid.title - 20 * grid.s
            let height = grid.row(.compact)
            // Measure from the row's own origin in the same pass, wherever the host places the row.
            let content = result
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
            let resting = try await titleFrame(scale: scale, selected: false)
            XCTAssertGreaterThan(resting.width, 0)
            // Every layout pass measures the same title, even one made before the host's final size.
            let early = try await titleFrame(scale: scale, selected: false, earlyHeight: 18 * scale)
            let selected = try await titleFrame(scale: scale, selected: true)
            XCTAssertEqual(early, resting)
            XCTAssertEqual(selected, resting)
        }
    }

    @MainActor
    func testPickerUsesHeightStepsThroughNoMatchesAndStartOver() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        defer { store.dismiss() }

        store.present(app: "com.example.invented-writer")
        try await eventually { store.settled && store.libraryReady }
        let grid = PickerGrid(s: store.scale)
        let available = CGSize(width: grid.width, height: 700)
        let fresh = store.openingHeight(grid, available: available)
        XCTAssertEqual(fresh, CGFloat(LayoutTokens.pickerEmptyHeight) * grid.s)
        store.type("lantern")
        try await eventually { store.settled && store.showsList }
        let expanded = store.openingHeight(grid, available: available)
        XCTAssertEqual(expanded, CGFloat(LayoutTokens.pickerResultsHeight) * grid.s)

        store.type("zzqxv")
        try await eventually { store.settled && store.screen?.empty?.kind == .noMatches }
        XCTAssertTrue(store.showsFooter)
        XCTAssertFalse(store.canRun(.deliver))
        XCTAssertEqual(store.openingHeight(grid, available: available), expanded)

        store.startOver()
        try await eventually { store.settled && store.query.isEmpty }
        XCTAssertEqual(store.openingHeight(grid, available: available), fresh)
    }
}
