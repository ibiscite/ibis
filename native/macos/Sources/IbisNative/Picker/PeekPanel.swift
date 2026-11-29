import AppKit
import SwiftUI

/// Peek, as Quick Look shows a file: a panel of its own near the picker,
/// on the system's glass. It never takes the keyboard, so typing goes on.
@MainActor
final class PeekPanel: NSPanel {
    private let host = NSHostingView(rootView: PeekView(row: nil))
    private var row: PickerRow?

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

    /// Shows `row` on the picker's display, or hides Peek when `row` is nil.
    func show(_ row: PickerRow?, beside picker: NSRect) {
        guard let row else {
            self.row = nil
            orderOut(nil)
            return
        }
        if row != self.row {
            self.row = row
            host.rootView = PeekView(row: row)
        }
        let center = CGPoint(x: picker.midX, y: picker.midY)
        let display = NSScreen.screens.first { $0.frame.contains(center) } ?? NSScreen.main
        let area = display?.visibleFrame ?? picker
        let frame = Self.placement(size: host.fittingSize, beside: picker, within: area,
                                   direction: NSApp.userInterfaceLayoutDirection)
        setFrame(frame, display: true)
        orderFront(nil)
    }

    nonisolated static func placement(size: CGSize, beside picker: CGRect, within area: CGRect,
                                     direction: NSUserInterfaceLayoutDirection) -> CGRect {
        let gap: CGFloat = 10
        let width = min(size.width, area.width)
        let height = min(size.height, area.height)
        let besideY = min(max(picker.maxY - height, area.minY), area.maxY - height)
        let centeredX = min(max(picker.midX - width / 2, area.minX), area.maxX - width)
        let right = CGRect(x: picker.maxX + gap, y: besideY, width: width, height: height)
        let left = CGRect(x: picker.minX - gap - width, y: besideY, width: width, height: height)
        let prefersLeft = direction == .rightToLeft
        let sides = prefersLeft ? [left, right] : [right, left]
        let candidates = sides + [
            CGRect(x: centeredX, y: picker.minY - gap - height, width: width, height: height),
            CGRect(x: centeredX, y: picker.maxY + gap, width: width, height: height),
        ]
        if let frame = candidates.first(where: { area.contains($0) }) { return frame }

        // If there is room nowhere around the picker, use the edge with more room beside it.
        let roomOnRight = area.maxX - picker.maxX
        let roomOnLeft = picker.minX - area.minX
        let useLeftEdge = roomOnLeft > roomOnRight || (roomOnLeft == roomOnRight && prefersLeft)
        let edge = useLeftEdge ? area.minX : area.maxX - width
        return CGRect(x: edge, y: besideY, width: width, height: height)
    }
}

private struct PeekView: View {
    let row: PickerRow?

    var body: some View {
        if let row {
            VStack(alignment: .leading, spacing: 8) {
                Label(row.kindLabel, systemImage: row.kind.symbol)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                Text(row.title ?? PickerWords.text(.untitled))
                    .font(.title3.weight(.semibold))
                    .fixedSize(horizontal: false, vertical: true)
                if !row.authors.isEmpty {
                    Text(row.authors.joined(separator: ", "))
                        .foregroundStyle(.primary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                HStack(spacing: 6) {
                    if let journal = row.journal { Text(journal).italic() }
                    Text(row.year ?? PickerWords.text(.noDate))
                }
                .foregroundStyle(.secondary)
                if let key = row.citationKey {
                    Text(key)
                        .font(.callout.monospaced())
                        .foregroundStyle(.secondary)
                        .textSelection(.enabled)
                        .padding(.top, 2)
                }
            }
            .frame(width: 300, alignment: .leading)
            .padding(18)
            .accessibilityElement(children: .combine)
        }
    }
}
