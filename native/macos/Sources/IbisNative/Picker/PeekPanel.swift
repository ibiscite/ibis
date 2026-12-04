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

    func show(_ preview: PickerPeek?, beside picker: NSRect, grid: PickerGrid, visibleFrame: (NSScreen) -> NSRect) {
        guard let preview else {
            if host.rootView != nil { hide() }
            return
        }
        let center = CGPoint(x: picker.midX, y: picker.midY)
        let display = NSScreen.screens.first { $0.frame.contains(center) } ?? NSScreen.main
        let area = display.map(visibleFrame) ?? picker
        let width = min(300 * grid.s + 2 * grid.edge, area.width)
        let current = host.rootView
        if preview != current?.preview || grid.s != current?.grid.s || width != current?.width {
            host.rootView = PeekView(preview: preview, grid: grid, width: width)
        }
        let frame = PanelPlacement.beside(size: host.fittingSize, anchor: picker, within: area,
                                         direction: NSApp.userInterfaceLayoutDirection)
        setFrame(frame, display: true)
        orderFront(nil)
    }
}

private struct PeekView: View {
    let preview: PickerPeek
    let grid: PickerGrid
    let width: CGFloat

    var body: some View {
        VStack(alignment: .leading, spacing: grid.rowInset) {
            Text(preview.heading)
                .pickerText(.heading, grid)
                .fixedSize(horizontal: false, vertical: true)
            if let entry = preview.entry {
                rendered(entry)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(12 * grid.s)
                    .background(Color(nsColor: .controlBackgroundColor).opacity(0.72),
                                in: RoundedRectangle(cornerRadius: 10 * grid.s))
            }
            if let citation = preview.citation {
                rendered(citation)
            }
            if let note = preview.note {
                Text(note)
                    .pickerText(.quiet, grid)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .pickerText(.body, grid)
        .padding(grid.edge)
        .frame(width: width, alignment: .leading)
        .accessibilityElement(children: .combine)
    }

    private func rendered(_ value: PickerPeekText) -> some View {
        Text(CitationText.styled(value.display, fallback: value.text, grid: grid, singleLine: false))
            .fixedSize(horizontal: false, vertical: true)
            .textSelection(.enabled)
    }
}
