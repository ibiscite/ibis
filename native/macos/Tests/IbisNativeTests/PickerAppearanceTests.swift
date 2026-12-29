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
    func testRowActionsKeepTheTitleFrameWhenShown() async throws {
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
                                   note: nil, number: nil, size: .small,
                                   marksColumns: true, actions: RowActions(toggle: {}, peek: {}))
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
    func testPickerKeepsTheOpeningFrameThroughSearchAndStartOver() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.pinnedDestination = ("Invented Writer", .copied(reason: .copyOnly))
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences())
        panel.pinned = ("com.apple.TextEdit", "TextEdit", NSScreen.main)
        panel.summon()
        defer { panel.dismiss(forDelivery: true) }

        func fitted() -> Bool {
            abs(panel.frame.height - store.heightLimit) < 1
        }

        func resultsLaidOut(_ count: Int) -> Bool {
            store.rows.count == count && Set(store.measurements.rows.keys) == Set(store.rows.map(\.id))
                && abs(store.measurements.chromeHeight + store.measurements.list.height - store.heightLimit) < 1
        }

        try await eventually { panel.isVisible && store.settled && store.libraryReady && fitted() && store.anchors[.query] != nil }
        let fresh = panel.frame
        let query = try XCTUnwrap(store.anchors[.query])
        let first = try XCTUnwrap(store.rows.first?.id)
        try await eventually {
            store.anchors[.referenceRow(first)] != nil && store.anchors[.status] != nil
                && store.anchors[.documentCheck] != nil
        }
        let check = try XCTUnwrap(store.anchors[.documentCheck])
        XCTAssertGreaterThanOrEqual(check.minY, try XCTUnwrap(store.anchors[.results]).maxY - 0.5)
        XCTAssertEqual(store.engineNotice?.kind, .tip)
        let rowTop = try XCTUnwrap(store.anchors[.referenceRow(first)]).minY
        XCTAssertGreaterThan(try XCTUnwrap(store.anchors[.status]).minY, rowTop)
        store.type("lantern")
        try await eventually(details: "Fit the single result",
                             observed: "\(store.rows.count) results, measured \(store.heightLimit), frame \(panel.frame)") {
            store.settled && resultsLaidOut(1) && fitted() && store.anchors[.delivery] != nil
        }
        let button = try XCTUnwrap(store.anchors[.delivery])
        XCTAssertNil(store.anchors[.documentCheck])
        XCTAssertNil(store.engineNotice)
        let match = try XCTUnwrap(store.rows.first?.id)
        XCTAssertEqual(try XCTUnwrap(store.anchors[.referenceRow(match)]).minY, rowTop, accuracy: 0.5)
        XCTAssertEqual(panel.frame, fresh)
        store.type("invented")
        try await eventually { store.settled && resultsLaidOut(2) && fitted() }
        XCTAssertEqual(panel.frame, fresh)
        XCTAssertEqual(try XCTUnwrap(store.anchors[.delivery]).maxY, button.maxY, accuracy: 0.5)

        store.type("lantern zzqxv")
        try await eventually {
            store.settled && store.resultSections.first?.word == "lantern"
                && resultsLaidOut(3) && store.screen?.lookupLine != nil && fitted()
        }
        XCTAssertEqual(store.resultSections.first?.word, "lantern")
        XCTAssertEqual(store.references.count, 1)
        let lookup = try XCTUnwrap(store.rows.first { $0.command == .lookupOnline })
        XCTAssertEqual(store.highlight, lookup.id)
        XCTAssertEqual(store.rows.last?.command, .leavePlaceholder)
        XCTAssertEqual(panel.frame, fresh)
        store.type("zzqxv")
        try await eventually {
            store.settled && store.screen?.lookupLine != nil && store.anchors[.delivery] != nil && fitted()
        }
        XCTAssertTrue(store.showsFooter)
        XCTAssertTrue(store.references.isEmpty)
        XCTAssertFalse(store.canRun(.deliver))
        XCTAssertEqual(panel.frame, fresh)
        XCTAssertEqual(try XCTUnwrap(store.anchors[.query]).minY, query.minY, accuracy: 0.5)

        store.startOver()
        try await eventually(details: "Start Over fits the fresh content below the same search",
                             observed: "query \(store.query), measured \(store.heightLimit), frame \(panel.frame)") {
            store.settled && store.query.isEmpty && fitted() && store.anchors[.documentCheck] != nil
        }
        XCTAssertEqual(panel.frame, fresh)
        XCTAssertEqual(try XCTUnwrap(store.anchors[.query]).minY, query.minY, accuracy: 0.5)
    }

    @MainActor
    func testPickerFramesStayInPlaceWhenSelectingAddingAndOpeningPopovers() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences())
        panel.pinned = ("com.apple.TextEdit", "TextEdit", NSScreen.main)
        store.pinnedDestination = ("TextEdit", .pasteSent)
        panel.summon()
        defer { panel.dismiss(forDelivery: true) }
        try await eventually { store.settled && store.libraryReady }
        store.type("invented")
        try await eventually { store.settled && store.rows.count == 2 && store.anchors[.delivery] != nil }
        let ids = store.rows.map(\.id)
        let keys: [PickerStore.Anchor] = [.query, .glyph, .results, .citation, .citationQuote,
                                         .footerChrome, .format, .actions, .delivery]
            + ids.flatMap { [.referenceRow($0), .referenceTitle($0), .referenceActions($0)] }
        let required = keys + [.citationText]
        var sampled: [PickerStore.Anchor: CGRect] = [:]
        var steadySince = ContinuousClock.now
        try await eventually(details: "All picker rails fit the settled panel",
                             observed: "missing \(required.filter { store.anchors[$0] == nil }), fitted \(panel.frame.height), measured \(store.heightLimit), notice \(String(describing: store.engineNotice?.kind))") {
            let anchors = store.anchors.filter { required.contains($0.key) }
            if anchors != sampled {
                sampled = anchors
                steadySince = .now
            }
            return store.settled && anchors.count == required.count
                && abs(panel.frame.height - store.heightLimit) <= 0.5
                && steadySince.duration(to: .now) > .milliseconds(150)
        }
        let before = try keys.map { try XCTUnwrap(store.anchors[$0]) }
        let textStart = try XCTUnwrap(store.anchors[.citationText]).minX
        let top = panel.frame.maxY
        let height = panel.frame.height
        let trail = FocusTrail.record(panel)
        defer { trail.stop(panel) }

        func shelfState() -> String {
            "\(panel.keyboardSnapshot), shelf=\(store.citationDetailsOpen), locatorFocus=\(store.locatorField?.hasFocus == true), "
                + "formatAnchor=\(store.anchors[.format] != nil), height=\(panel.frame.height) vs \(height)"
                + FocusTrail.report(for: panel)
        }

        func check(_ interaction: String) throws {
            XCTAssertEqual(panel.frame.maxY, top, accuracy: 0.5, interaction)
            XCTAssertEqual(panel.frame.height, height, accuracy: 0.5, interaction)
            for (key, expected) in zip(keys, before) {
                let actual = try XCTUnwrap(store.anchors[key], "\(interaction): \(key)")
                XCTAssertEqual(actual.minX, expected.minX, accuracy: 0.5, "\(interaction): \(key)")
                XCTAssertEqual(actual.minY, expected.minY, accuracy: 0.5, "\(interaction): \(key)")
                XCTAssertEqual(actual.width, expected.width, accuracy: 0.5, "\(interaction): \(key)")
                XCTAssertEqual(actual.height, expected.height, accuracy: 0.5, "\(interaction): \(key)")
            }
            let text = try XCTUnwrap(store.anchors[.citationText])
            let quote = try XCTUnwrap(store.anchors[.citationQuote])
            XCTAssertEqual(text.minX, textStart, accuracy: 0.5, interaction)
            XCTAssertTrue((text.minY...text.maxY).contains(quote.midY), interaction)
        }

        let other = try XCTUnwrap(ids.first { $0 != store.highlight })
        store.highlight(other)
        try await eventually { store.settled && store.highlight == other }
        try check("Selecting a different row")
        store.toggle(other)
        try await eventually { store.settled && store.isAdded(other) && store.anchors[.citationText] != nil }
        try check("Adding a reference")

        try await panel.focus(.citation)
        try send(" ", key: UInt16(kVK_Space), to: panel)
        // A single staged reference opens in place. A group still opens the reference list.
        let single = store.citation.count == 1
        try await eventually {
            single ? store.editingInPopover && store.locatorField?.hasFocus == true
                : store.citationDetailsOpen && store.anchors[.emptyBody] != nil
        }
        let citation = try XCTUnwrap(store.anchors[.citation])
        XCTAssertEqual(citation.minY, sampled[.citation]!.minY, accuracy: 0.5)
        XCTAssertEqual(panel.frame.maxY, top, accuracy: 0.5, "Opening the citation's references")
        FocusTrail.note("before shelf Escape: \(panel.keyboardState)", for: panel)
        try send("\u{1b}", key: UInt16(kVK_Escape), to: store.locatorField?.window ?? panel)
        FocusTrail.note("after shelf Escape: \(panel.keyboardState)", for: panel)
        try await eventually(details: "Escape closes the citation shelf and restores search",
                             observed: shelfState()) {
            !store.citationDetailsOpen && store.editing == nil && panel.searchField?.hasFocus == true
                && store.anchors[.referenceRow(other)] != nil && abs(panel.frame.height - height) <= 0.5
        }
        try check("Closing the citation shelf")

        store.edit(try XCTUnwrap(store.entry(other)?.editTarget))
        try await eventually(details: "Opening a locator in the citation shelf",
                             observed: shelfState()) {
            store.locatorField?.window === panel && store.locatorField?.hasFocus == true
        }
        // The locator opens under its reference in the citation's references.
        XCTAssertEqual(panel.frame.maxY, top, accuracy: 0.5, "Opening locator details")
        FocusTrail.note("before locator Escape: \(panel.keyboardState)", for: panel)
        try send("\u{1b}", key: UInt16(kVK_Escape), to: panel)
        FocusTrail.note("after locator Escape: \(panel.keyboardState)", for: panel)
        try await eventually(details: "Closing locator details restores search and the picker frame", observed: shelfState()) {
            store.editing == nil && !store.citationDetailsOpen && panel.searchField?.hasFocus == true
                && store.anchors[.referenceRow(other)] != nil && abs(panel.frame.height - height) <= 0.5
        }
        try check("Closing locator details")

        store.openFormatMenu()
        try await eventually { store.formatMode?.preview?.citation != nil && panel.searchField?.hasFocus == true }
        XCTAssertFalse(store.citationDetailsOpen, "Format replaces the citation's references.")
        XCTAssertEqual(panel.frame.maxY, top, accuracy: 0.5)
        let queryInFormat = try XCTUnwrap(store.anchors[.query])
        let oldQuery = try XCTUnwrap(before.first)
        XCTAssertEqual(queryInFormat.origin.x, oldQuery.origin.x, accuracy: 0.5)
        XCTAssertEqual(queryInFormat.origin.y, oldQuery.origin.y, accuracy: 0.5)
        XCTAssertEqual(queryInFormat.width, oldQuery.width, accuracy: 0.5)
        XCTAssertTrue(store.escape())
        try await eventually {
            !store.formatMenuOpen && panel.searchField?.hasFocus == true && store.anchors[.delivery] != nil
                && abs(panel.frame.height - height) <= 0.5
        }
        XCTAssertEqual(store.query, "invented")
        try check("Closing Format")
        let format = try XCTUnwrap(store.anchors[.format])
        let footer = try [PickerStore.Anchor.format, .actions, .delivery].map { try XCTUnwrap(store.anchors[$0]) }
        for button in footer {
            XCTAssertEqual(button.midY, format.midY, accuracy: 0.5)
            XCTAssertEqual(button.height, format.height, accuracy: 0.5)
        }
        print("Stable picker frames \(zip(keys, before).map { "\($0.0)=\($0.1)" }.joined(separator: ", "))")
    }
}
