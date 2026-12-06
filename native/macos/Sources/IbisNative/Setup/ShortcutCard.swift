import AppKit
import Combine
import SwiftUI

/// Stays above the writing app while the person tries the registered shortcut.
@MainActor
final class ShortcutCard: NSPanel {
    private var registration: AnyCancellable?
    private var applicationChanges: AnyCancellable?
    private var retry: Task<Void, Never>?

    init() {
        super.init(contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: true)
        isFloatingPanel = true
        level = .floating
        animationBehavior = .none
        isOpaque = false
        backgroundColor = .clear
        hasShadow = true
        hidesOnDeactivate = false
        isExcludedFromWindowsMenu = true
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
    }

    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }

    func show(shortcuts: OpeningShortcuts, change: @escaping () -> Void) {
        hide()
        applicationChanges = NSWorkspace.shared.notificationCenter
            .publisher(for: NSWorkspace.didActivateApplicationNotification)
            .receive(on: DispatchQueue.main)
            .sink { [weak self] _ in self?.place() }
        registration = shortcuts.$active.sink { [weak self, weak shortcuts] active in
            guard let self, let shortcuts else { return }
            let taken = shortcuts.takenShortcut
            let title = active.map { PickerWords.text(.shortcutCardTitle, $0.label) }
                ?? taken.map { PickerWords.text(.shortcutCardTaken, $0.label) }
                ?? PickerWords.text(shortcuts.registrationIssue ?? .missingShortcut)
            let line: String? = if active == nil { nil }
                else if let taken { PickerWords.text(.shortcutCardTaken, taken.label) }
                else { PickerWords.text(.shortcutCardLine) }
            let needsChange = shortcuts.registrationIssue != nil || active == nil
            let host = CardHost(rootView: CardView(title: title, line: line,
                                                  close: { [weak self] in self?.hide() },
                                                  change: needsChange ? change : nil))
            host.safeAreaRegions = []
            contentView = SystemGlass(content: host, corner: 22, readable: true)
            place(size: host.fittingSize)
            orderFrontRegardless()
            NSAccessibility.post(element: self, notification: .announcementRequested,
                                 userInfo: [.announcement: [title, line].compactMap { $0 }.joined(separator: " "),
                                            .priority: NSAccessibilityPriorityLevel.high.rawValue])
            if taken == nil {
                retry?.cancel()
                retry = nil
            } else if retry == nil {
                retry = Task { [weak shortcuts] in
                    while let shortcuts, !Task.isCancelled {
                        do { try await Task.sleep(for: .seconds(1)) } catch { return }
                        shortcuts.retryRegistration()
                    }
                }
            }
        }
    }

    func hide() {
        registration = nil
        applicationChanges = nil
        retry?.cancel()
        retry = nil
        orderOut(nil)
        contentView = nil
    }

    private func place(size: CGSize? = nil) {
        guard contentView != nil,
              let area = PickerPlacement.targetScreen(for: NSWorkspace.shared.frontmostApplication)?.visibleFrame
        else { return }
        let size = size ?? frame.size
        setFrame(NSRect(x: area.midX - size.width / 2, y: area.maxY - size.height - 16,
                        width: size.width, height: size.height), display: true)
    }

    private final class CardHost: NSHostingView<CardView> {
        override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    }

    private struct CardView: View {
        let title: String
        let line: String?
        let close: () -> Void
        let change: (() -> Void)?

        var body: some View {
            VStack(alignment: .leading, spacing: 8) {
                Text(title).font(.headline).accessibilityAddTraits(.isHeader)
                if let line { Text(line).foregroundStyle(NativeInk.quietText) }
                HStack(spacing: 12) {
                    Spacer()
                    Button(PickerWords.text(.shortcutCardClose), action: close)
                    if let change {
                        Button(PickerWords.text(.shortcutCardChange), action: change)
                            .buttonStyle(.borderedProminent)
                    }
                }
                .controlSize(.large)
            }
            .fixedSize(horizontal: false, vertical: true)
            .padding(16)
            .frame(width: 320)
        }
    }
}
