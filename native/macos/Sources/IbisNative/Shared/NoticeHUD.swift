import AppKit
import SwiftUI

/// A short notice near the top of the screen, as the system's own volume
/// and brightness HUDs show one. It never takes focus, stays longer for
/// VoiceOver to read it, and a receipt can offer Undo.
@MainActor
final class NoticeHUD {
    enum Kind { case info, confirmation, copy }

    static let shared = NoticeHUD()

    static func announce(_ text: String) {
        NSAccessibility.post(element: NSApp as Any, notification: .announcementRequested,
                             userInfo: [.announcement: text, .priority: NSAccessibilityPriorityLevel.high.rawValue])
    }
    private var panel: NSPanel?
    private var hide: DispatchWorkItem?
    static let actionSeconds = 7.0
    private(set) var receipt = 0
    /// The receipt's beaks in window points, for review captures only.
    var reviewMarks: [Int: CGRect] = [:]

    @discardableResult
    func show(_ text: String, kind: Kind = .info, animate: Bool = false, on display: NSScreen? = nil,
              actionTitle: String? = nil, undo: (() -> Void)? = nil) -> NSWindow {
        let shown = receipt &+ 1
        let notice = NoticeView(text: text, kind: kind, animate: animate, actionTitle: actionTitle, undo: undo.map { action in
            { [weak self] in
                guard let self, self.receipt == shown else { return }
                self.dismiss(shown)
                action()
            }
        })
        return present(notice, spoken: text, on: display, holdsUndo: undo != nil)
    }

    /// A helper may exit after another notice has taken the same panel.
    func dismiss(_ shown: Int) {
        guard receipt == shown else { return }
        receipt &+= 1
        hide?.cancel()
        panel?.orderOut(nil)
        panel?.contentViewController = nil
    }

    /// The copy receipt: one line in one pill, "Copied" and then, between the
    /// beaks, what was copied. VoiceOver hears the engine's whole sentence.
    @discardableResult
    func showCopy(_ spoken: String, copied: String?, animate: Bool = false, on display: NSScreen? = nil) -> NSWindow {
        reviewMarks = [:]
        return present(CopyReceiptView(copied: copied, animate: animate), spoken: spoken, on: display, holdsUndo: false)
    }

    private func present(_ notice: some View, spoken text: String, on display: NSScreen?, holdsUndo: Bool) -> NSWindow {
        let screen = display ?? NSScreen.screens.first { $0.frame.contains(NSEvent.mouseLocation) } ?? NSScreen.main
        let area = screen?.visibleFrame ?? .zero
        // As wide as the picker at most, and always inside the screen's edges.
        let width = max(1, min(CGFloat(LayoutTokens.pickerMacWidth), area.width - 2 * DesignTokens.gapSection))
        // Room around the pill for the glass's own shadow, so it isn't clipped at the window edge.
        let margin = DesignTokens.gapSection
        let host = NSHostingController(rootView: notice
            .padding(margin)
            .environment(\.backgroundMaterial, .regular))
        host.safeAreaRegions = []
        host.sizingOptions = []
        let fitting = host.sizeThatFits(in: NSSize(width: width, height: area.height))
        let size = NSSize(width: min(ceil(fitting.width), width + 2 * margin), height: ceil(fitting.height))
        let panel = self.panel ?? Self.makePanel()
        self.panel = panel
        panel.contentViewController = host
        panel.ignoresMouseEvents = !holdsUndo
        let x = min(max(area.midX - size.width / 2, area.minX), area.maxX - size.width)
        panel.setFrame(NSRect(x: x, y: area.maxY - size.height - 48 + margin,
                              width: size.width, height: size.height), display: true)
        panel.alphaValue = 1
        panel.orderFrontRegardless()
        Self.announce(text)
        hide?.cancel()
        receipt &+= 1
        let shown = receipt
        let work = DispatchWorkItem { [weak self] in self?.fade(shown) }
        hide = work
        let seconds = !holdsUndo ? (NSWorkspace.shared.isVoiceOverEnabled ? 4.0 : 3.0) : Self.actionSeconds
        DispatchQueue.main.asyncAfter(deadline: .now() + seconds, execute: work)
        return panel
    }

    private func fade(_ shown: Int) {
        guard receipt == shown, let panel else { return }
        if NSWorkspace.shared.accessibilityDisplayShouldReduceMotion { panel.orderOut(nil); return }
        NSAnimationContext.runAnimationGroup({ $0.duration = 0.25; panel.animator().alphaValue = 0 },
                                             completionHandler: { [weak self] in
            MainActor.assumeIsolated {
                if self?.receipt == shown { panel.orderOut(nil) }
            }
        })
    }

    private static func makePanel() -> NSPanel {
        let panel = NSPanel(contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel],
                            backing: .buffered, defer: true)
        panel.level = .statusBar
        panel.isOpaque = false
        panel.backgroundColor = .clear
        // The pill draws its own soft shadow; a window shadow outlines the clear margin instead.
        panel.hasShadow = false
        panel.ignoresMouseEvents = true
        panel.hidesOnDeactivate = false
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle, .stationary]
        return panel
    }
}

private struct NoticeView: View {
    let text: String
    let kind: NoticeHUD.Kind
    let animate: Bool
    let actionTitle: String?
    let undo: (() -> Void)?
    @Environment(\.colorScheme) private var scheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var arrived = false

    private var motion: Bool { animate && !reduceMotion && kind != .info }

    var body: some View {
        HStack(spacing: DesignTokens.gapRelated) {
            if let mark = PickerArt.image("pickerQuote", in: scheme) {
                Image(nsImage: mark).resizable().scaledToFit()
                    .frame(width: MacLayout.iconWidth, height: MacLayout.iconWidth)
                    .accessibilityHidden(true)
            }
            Text(text).macTextStyle(.body).fontWeight(.medium)
                .layoutPriority(1)
            let symbol = Image(systemName: kind == .info ? "info.circle" : "checkmark.circle.fill")
                .foregroundStyle(.secondary).fixedSize().accessibilityHidden(true)
            if motion { symbol.symbolEffect(.bounce, value: arrived) }
            else { symbol }
            if let undo {
                Button(actionTitle ?? PickerWords.text(.undo), action: undo)
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .allowsWindowActivationEvents()
            }
        }
        .hudCapsule()
        .onAppear {
            if motion { withAnimation(.easeInOut(duration: 0.22)) { arrived = true } }
        }
    }
}

/// "Copied", quiet, then the citation between an opening and a closing beak.
private struct CopyReceiptView: View {
    let copied: String?
    let animate: Bool
    @Environment(\.colorScheme) private var scheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var arrived = false

    var body: some View {
        HStack(spacing: DesignTokens.gapRelated) {
            // Green confirms on the mark: green text reads under 4.5:1 on light glass.
            Label {
                Text(PickerWords.text(.copied))
            } icon: {
                Image(systemName: "checkmark.circle.fill").foregroundStyle(.green)
            }
            .macTextStyle(.body)
            .fixedSize()
            if let copied {
                HStack(spacing: DesignTokens.gapTight) {
                    beak(0)
                    Self.start(of: copied.replacingOccurrences(of: "\n", with: " "))
                        .macTextStyle(.body).fontWeight(.medium)
                    // A closing quotation mark is the opening one turned half a turn.
                    beak(1).rotationEffect(.degrees(180))
                }
            }
        }
        .hudCapsule(darken: scheme == .dark)
        .scaleEffect(arrived || !animate || reduceMotion ? 1 : 0.96)
        .onAppear {
            if animate && !reduceMotion { withAnimation(.easeOut(duration: 0.22)) { arrived = true } }
        }
    }

    /// The citation's start, cut after its last whole word that fits.
    private static func start(of text: String) -> some View {
        let words = text.split(separator: " ", omittingEmptySubsequences: true)
        let shorter = (1..<max(1, words.count)).reversed().map { words.prefix($0).joined(separator: " ") + "…" }
        return ViewThatFits(in: .horizontal) {
            Text(text).lineLimit(1).fixedSize()
            ForEach(shorter, id: \.self) { Text($0).lineLimit(1).fixedSize() }
            Text(text).lineLimit(1).truncationMode(.tail)
        }
    }

    /// The beak takes the height of the text beside it.
    @ViewBuilder private func beak(_ end: Int) -> some View {
        if let mark = PickerArt.image("pickerQuote", in: scheme) {
            Image(nsImage: mark).resizable().scaledToFit()
                .frame(height: NSFont.preferredFont(forTextStyle: .body).pointSize)
                .accessibilityHidden(true)
                .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { frame in
                    if ReviewState.requested != nil { NoticeHUD.shared.reviewMarks[end] = frame }
                }
        }
    }
}

private extension View {
    /// The HUD's one shape: glass in a capsule, as the system's own HUDs draw it. The ends
    /// are as deep as half the height, so the line starts where the curve ends.
    func hudCapsule(darken: Bool = false) -> some View {
        padding(.horizontal, DesignTokens.gapPage)
            .padding(.vertical, DesignTokens.gapRelated + DesignTokens.gapTight)
            .fixedSize(horizontal: false, vertical: true)
            // Keep white text legible even when the glass samples a bright wallpaper.
            .background(Color(nsColor: .windowBackgroundColor).opacity(darken ? 0.72 : 0), in: Capsule())
            .glassEffect(.regular, in: .capsule)
            .shadow(color: .black.opacity(0.16), radius: 12, y: 4)
    }
}
