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
    func show(_ row: PickerRow?, beside picker: NSRect, grid: PickerGrid, visibleFrame: (NSScreen) -> NSRect) {
        guard let row else {
            if host.rootView != nil { hide() }
            return
        }
        let center = CGPoint(x: picker.midX, y: picker.midY)
        let display = NSScreen.screens.first { $0.frame.contains(center) } ?? NSScreen.main
        let area = display.map(visibleFrame) ?? picker
        let width = min(300 * grid.s + 2 * grid.edge, area.width)
        let current = host.rootView
        if row != current?.row || grid.s != current?.grid.s || width != current?.width {
            host.rootView = PeekView(row: row, grid: grid, width: width)
        }
        let frame = PanelPlacement.beside(size: host.fittingSize, anchor: picker, within: area,
                                         direction: NSApp.userInterfaceLayoutDirection)
        setFrame(frame, display: true)
        orderFront(nil)
    }
}

private struct PeekView: View {
    let row: PickerRow
    let grid: PickerGrid
    let width: CGFloat

    var body: some View {
        VStack(alignment: .leading, spacing: grid.rowInset) {
            Label(row.kindLabel, systemImage: row.kind.symbol)
                .font(grid.font(10))
                .foregroundStyle(.secondary)
            Text(row.title ?? PickerWords.text(.untitled))
                .font(grid.font(15, .semibold))
                .fixedSize(horizontal: false, vertical: true)
            if !row.authors.isEmpty {
                Text(row.authors.joined(separator: ", "))
                    .foregroundStyle(.primary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if row.journal != nil || row.year != nil {
                HStack(spacing: 6 * grid.s) {
                    if let journal = row.journal { Text(journal).italic() }
                    if let year = row.year { Text(year) }
                }
                .foregroundStyle(.secondary)
            }
            if let key = row.citationKey {
                Text(key)
                    .font(grid.font(12).monospaced())
                    .foregroundStyle(.secondary)
                    .textSelection(.enabled)
                    .padding(.top, 2 * grid.s)
            }
        }
        .font(grid.font(13))
        .padding(grid.edge)
        .frame(width: width, alignment: .leading)
        .accessibilityElement(children: .combine)
    }
}
