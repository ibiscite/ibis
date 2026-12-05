import AppKit
import SwiftUI

/// Peek, as Quick Look shows a file: a panel of its own near the picker,
/// on the system's glass. It never takes the keyboard, so typing goes on.
@MainActor
final class PeekPanel: NSPanel {
    private let host = NSHostingView<PeekView?>(rootView: nil)

    init() {
        super.init(contentRect: NSRect(x: 0, y: 0, width: 320, height: 200),
                   styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: true)
        isFloatingPanel = true
        level = .floating
        isOpaque = false
        backgroundColor = .clear
        hasShadow = true
        hidesOnDeactivate = false
        isExcludedFromWindowsMenu = true
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        host.safeAreaRegions = []
        contentView = SystemGlass(content: host, corner: 22, readable: true)
    }

    override var canBecomeKey: Bool { false }

    func hide() {
        orderOut(nil)
        host.rootView = nil
    }

    /// Shows `row` on the picker's display, or hides Peek when `row` is nil.
    func show(_ row: PickerRow?, rendered: PickerPeek? = nil, beside picker: NSRect, grid: PickerGrid,
              visibleFrame: (NSScreen) -> NSRect) {
        guard let row else {
            if host.rootView != nil { hide() }
            return
        }
        let center = CGPoint(x: picker.midX, y: picker.midY)
        let display = NSScreen.screens.first { $0.frame.contains(center) } ?? NSScreen.main
        let area = display.map(visibleFrame) ?? picker
        let width = min(300 * grid.s + 2 * grid.edge, area.width)
        let current = host.rootView
        let height = area.height
        if row != current?.row || rendered != current?.rendered || grid.s != current?.grid.s
            || width != current?.width || height != current?.height {
            host.rootView = PeekView(row: row, rendered: rendered, grid: grid, width: width, height: height)
        }
        let frame = PanelPlacement.beside(size: host.fittingSize, anchor: picker, within: area,
                                         direction: NSApp.userInterfaceLayoutDirection)
        setFrame(frame, display: true)
        orderFront(nil)
    }
}

private struct PeekView: View {
    let row: PickerRow
    let rendered: PickerPeek?
    let grid: PickerGrid
    let width: CGFloat
    let height: CGFloat

    var body: some View {
        ViewThatFits(in: .vertical) {
            content.fixedSize(horizontal: false, vertical: true)
            ScrollView { content }
        }
        .frame(width: width, alignment: .leading)
        .frame(maxHeight: height)
    }

    private var content: some View {
        VStack(alignment: .leading, spacing: grid.rowInset) {
            if rendered?.entry == nil { metadata }
            if let rendered {
                Text(rendered.heading).pickerText(.heading, grid)
                if let citation = rendered.citation { formatted(citation) }
                if let entry = rendered.entry { formatted(entry) }
                if let note = rendered.note { Text(note).pickerText(.quiet, grid) }
            }
        }
        .pickerText(.body, grid)
        .padding(grid.edge)
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .combine)
    }

    @ViewBuilder private var metadata: some View {
        Label(row.kindLabel, systemImage: row.kind.symbol)
            .pickerText(.heading, grid)
        Text(row.title)
            .pickerText(.panelTitle, grid)
            .fixedSize(horizontal: false, vertical: true)
        if !row.authors.isEmpty {
            Text(row.authors.joined(separator: ", "))
                .fixedSize(horizontal: false, vertical: true)
        }
        if row.journal != nil || row.year != nil {
            HStack(spacing: 6 * grid.s) {
                if let journal = row.journal { Text(journal).italic() }
                if let year = row.year { Text(year) }
            }
            .pickerText(.quiet, grid)
        }
        if let key = row.citationKey {
            Text(key)
                .pickerText(.quiet, grid)
                .monospaced()
                .textSelection(.enabled)
                .padding(.top, 2 * grid.s)
        }
    }

    private func formatted(_ value: PickerPeekText) -> some View {
        VStack(alignment: .leading, spacing: 4 * grid.s) {
            Text(value.label).pickerText(.quiet, grid)
            Text(CitationText.styled(value.display, fallback: value.text, grid: grid, singleLine: false))
                .fixedSize(horizontal: false, vertical: true)
                .textSelection(.enabled)
        }
    }
}
