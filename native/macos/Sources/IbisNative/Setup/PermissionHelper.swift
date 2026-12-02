import AppKit
import CIbisNative

/// macOS lets no app switch on its own Accessibility access, so Ibis opens the
/// list and waits beside it with instructions. The card follows the
/// System Settings window, watches the grant and closes once it is on.
@MainActor
final class PermissionHelper {
    static let shared = PermissionHelper()
    private var askedAtPaste = false
    private var panel: (window: NSPanel, naturalSize: NSSize)?
    private var watch: Task<Void, Never>?

    var isGranted: Bool { ibis_native_paste_granted() }
    var secureInputEnabled: Bool { ibis_native_secure_input_enabled() }
    var isShowing: Bool { panel?.window.isVisible == true }

    func show(ifEnabled enabled: Bool = true, granted: @escaping @MainActor () -> Void = {}) {
        guard enabled else { return }
        guard !isGranted else { return granted() }
        ibis_native_request_paste_access()
        if let pane = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility") {
            NSWorkspace.shared.open(pane)
        }
        let card = panel ?? PermissionCard.makePanel { [weak self] in self?.close() }
        panel = card
        place(card.window, naturalSize: card.naturalSize)
        card.window.orderFrontRegardless()
        watch?.cancel()
        watch = Task { [weak self] in
            for _ in 0 ..< 600 {
                try? await Task.sleep(for: .milliseconds(500))
                guard let self, !Task.isCancelled else { return }
                if self.isGranted {
                    self.close()
                    NSHapticFeedbackManager.defaultPerformer.perform(.levelChange, performanceTime: .now)
                    granted()
                    return
                }
                self.place(card.window, naturalSize: card.naturalSize)
            }
            self?.close()
        }
    }

    /// The first paste that needs access asks; later ones only copy and say so.
    func showAtPaste() {
        guard !askedAtPaste else { return }
        askedAtPaste = true
        show()
    }

    func close() {
        watch?.cancel()
        watch = nil
        panel?.window.orderOut(nil)
    }

    /// Shows the real card for a review capture without requesting access.
    func showForReview(on screen: NSScreen) -> NSWindow {
        let card = PermissionCard.makePanel(appURL: URL(fileURLWithPath: "/Applications/Ibis.app")) { [weak self] in
            self?.close()
        }
        panel = card
        let area = screen.visibleFrame
        card.window.setFrameOrigin(NSPoint(x: area.midX - card.naturalSize.width / 2,
                                           y: area.midY - card.naturalSize.height / 2))
        card.window.orderFrontRegardless()
        return card.window
    }

    /// Beside the System Settings window when it is on screen, else the top
    /// right of the screen, where System Settings will open.
    private func place(_ panel: NSPanel, naturalSize: NSSize) {
        let screens = NSScreen.screens
        let settings = Self.systemSettingsFrame()
        let index = settings.flatMap { PanelPlacement.displayIndex(for: $0, in: screens.map(\.frame)) }
        guard let screen = index.map({ screens[$0] }) ?? NSScreen.main ?? screens.first else { return }
        let area = screen.visibleFrame
        let frame = settings.map { PanelPlacement.beside(size: naturalSize, anchor: $0, within: area, gap: 12) }
            ?? PanelPlacement.topTrailing(size: naturalSize, within: area, margin: 24)
        if panel.frame != frame { panel.setFrame(frame, display: true) }
    }

    /// Window bounds need no screen recording access; only window titles do.
    private static func systemSettingsFrame() -> NSRect? {
        let pids = Set(NSRunningApplication.runningApplications(withBundleIdentifier: "com.apple.systempreferences")
            .map(\.processIdentifier))
        guard !pids.isEmpty,
              let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID)
                as? [[String: Any]],
              let primary = NSScreen.screens.first else { return nil }
        for window in list {
            guard let pid = window[kCGWindowOwnerPID as String] as? Int32, pids.contains(pid),
                  (window[kCGWindowLayer as String] as? Int) == 0,
                  let bounds = window[kCGWindowBounds as String] as? NSDictionary,
                  let rect = CGRect(dictionaryRepresentation: bounds), rect.width > 200 else { continue }
            return NSRect(x: rect.minX, y: primary.frame.maxY - rect.maxY, width: rect.width, height: rect.height)
        }
        return nil
    }
}
