import AppKit
import Carbon
import CIbisNative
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
    func testNearWordIsHeavyAndMarkedInEitherSelection() throws {
        for (text, word, span) in [
            ("Quiet Hérons", "Hérons", PickerRange(end: 12, start: 6)),
            ("𠀀研究中国历史", "中国", PickerRange(end: 5, start: 3)),
        ] {
            let mark = PickerMark(line: text, ranges: [span])
            for selected in [true, false] {
                let line = PickerSentence.marked(text, [mark], selected: selected)
                let range = try XCTUnwrap(line.range(of: word))
                XCTAssertNotNil(line[range].backgroundColor)
                XCTAssertEqual(line[range].inlinePresentationIntent, .stronglyEmphasized)
                XCTAssertNil(line[..<range.lowerBound].backgroundColor)
                XCTAssertNil(line[range.upperBound...].backgroundColor)
            }
        }
    }

    @MainActor
    func testPickerPresetScalesUnlessReadingSizeIsExplicit() {
        let windows: [PickerSize] = [.compact, .standard, .large]
        for text in [TextSize.smaller, .default, .larger] {
            let points = windows.map { PickerScale(window: $0, text: text).bodyPoints }
            let expected = text == .default ? [.smaller, .default, .larger] : [text, text, text]
            XCTAssertEqual(points, expected.map { PickerScale($0).bodyPoints })
        }
    }

    @MainActor
    func testNativeTextSizeKeepsTheDefaultHierarchy() async {
        let sizes: [(TextSize, TextSize)] = [(.smaller, .default), (.default, .larger)]
        for (small, large) in sizes {
            XCTAssertLessThan(PickerScale(small).searchFont.pointSize, PickerScale(large).searchFont.pointSize)
            XCTAssertLessThan(PickerScale(small).bodyPoints, PickerScale(large).bodyPoints)
            XCTAssertLessThan(PickerScale(small).iconWidth, PickerScale(large).iconWidth)
            XCTAssertLessThan(PickerScale(small).popoverWidth, PickerScale(large).popoverWidth)
        }
        XCTAssertEqual(MacTextStyle.font(.headline, at: .large), .headline)
        XCTAssertEqual(MacTextStyle.font(.subheadline, at: .large), .subheadline)
        XCTAssertNotEqual(MacTextStyle.font(.headline, at: .xLarge), MacTextStyle.font(.subheadline, at: .xLarge))
    }

    @MainActor
    func testHighlightKeepsTheTitleFrame() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let row = PickerRow(about: nil, authorCount: 0, authors: [], bylines: [], citation: nil, citationKey: nil,
                            cite: "fixture", command: nil, dateText: nil, firstAuthor: nil, flag: nil, fullByline: "",
                            id: ItemRef(key: "fixture", library: "fixture"), itemType: nil,
                            journal: nil, kind: .other, kindLabel: "Reference", lineParts: [], marks: nil, matchReasons: [], sentence: nil,
                            title: "Shorelines in motion: sediment, memory and the invented coast during summer",
                            year: nil)

        /// The title's frame from the first report. `earlyHeight` first lays the host out at another
        /// height, as can happen before a window gives its host the final size.
        func titleFrame(textSize: TextSize, selected: Bool,
                        earlyHeight: CGFloat? = nil) async throws -> CGRect {
            let result = ResultRow(row: row, highlighted: selected, emphasized: selected, added: false,
                                   note: nil, size: .small,
                                   marksColumns: true)
            var frame: CGRect?
            let scale = PickerScale(textSize)
            let width = CGFloat(LayoutTokens.pickerMacWidth) - scale.titleInset
            let height: CGFloat = 50
            // Measure from the row's own origin in the same pass, wherever the host places the row.
            let content = result
                .environment(\.pickerScale, scale)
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

        for size: TextSize in [.default, .larger] {
            let resting = try await titleFrame(textSize: size, selected: false)
            XCTAssertGreaterThan(resting.width, 0)
            // Every layout pass measures the same title, even one made before the host's final size.
            let early = try await titleFrame(textSize: size, selected: false, earlyHeight: 18)
            let selected = try await titleFrame(textSize: size, selected: true)
            XCTAssertEqual(early, resting)
            XCTAssertEqual(selected, resting)
        }
    }

    @MainActor
    func testPickerKeepsSearchAnchoredAndRestoresTheOpeningFrameAfterAdd() async throws {
        // A date-added would leave a Recently Added section to show after Add.
        let (fixture, panel) = try await pickerWindow(records: """
            [{"id":"invented-lanterns","citation-key":"vale2024lanterns","type":"book",
              "title":"Invented lanterns","author":[{"family":"Vale"}],"issued":{"date-parts":[[2024]]}}]
            """)
        defer { panel.dismiss(); withExtendedLifetime(fixture) {} }
        let store = panel.store
        let frame = panel.frame
        let query = panel.field.frame
        store.type("lantern")
        try await eventually { store.settled && store.references.count == 1 && store.scene?.main != nil }
        XCTAssertEqual(panel.frame, frame)
        XCTAssertEqual(panel.field.frame, query)
        store.pressButton("add")
        try await eventually { store.citation.first?.added == true && store.settled }
        XCTAssertFalse(store.referencesExpanded)
        try await eventually(observed: "frame=\(panel.frame), rows=\(store.references.count)") {
            panel.frame.height < frame.height
        }
        XCTAssertEqual(panel.frame.maxY, frame.maxY)
        XCTAssertEqual(panel.frame.width, frame.width)
        store.referencesExpanded = true
        try await eventually { panel.frame == frame }
        store.pressButton("cmd-StartOver")
        try await eventually { store.citation.isEmpty && panel.field.stringValue.isEmpty }
        XCTAssertFalse(store.referencesExpanded)
        XCTAssertEqual(panel.frame, frame)
    }

    @MainActor
    func testPickerFramesStayInPlaceWhenSelectingAddingAndOpeningPopovers() async throws {
        let (fixture, panel) = try await pickerWindow()
        defer { panel.dismiss(); withExtendedLifetime(fixture) {} }
        let store = panel.store
        store.type("invented")
        try await eventually { store.settled && store.scene?.main != nil }
        let frame = panel.frame
        let query = panel.field.frame
        store.pressButton("details", on: .reference(reference: 0))
        try await eventually { store.scene?.panel != nil }
        XCTAssertEqual(panel.frame, frame)
        XCTAssertTrue(panel.field.isHidden, "Search is hidden while the paper is open for editing.")
        store.pressButton("escape")
        try await eventually { store.scene?.panel == nil }
        panel.contentView?.layoutSubtreeIfNeeded()
        XCTAssertEqual(panel.frame, frame)
        XCTAssertFalse(panel.field.isHidden)
        XCTAssertEqual(panel.field.frame, query)
        XCTAssertEqual(panel.field.stringValue, "invented")
        store.pressButton("add")
        try await eventually { store.settled && store.citation.first?.added == true
            && store.scene?.sections.first?.kind == .recentlyAdded }
        XCTAssertFalse(store.referencesExpanded)
        XCTAssertEqual(panel.frame, frame)
    }
}
