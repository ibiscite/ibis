import AppKit
import CIbisNative
import SwiftUI

/// macOS lets no app switch on its own Accessibility access, so Ibis opens the
/// list and waits beside it with instructions. The card follows the
/// System Settings window, watches the grant and closes once it is on.
@MainActor
final class PermissionHelper {
    static let shared = PermissionHelper()
    private var askedAtPaste = false
    private var panel: (window: NSPanel, naturalSize: NSSize)?
    private var watch: Task<Void, Never>?

    func show(granted: @escaping @MainActor () -> Void = {}) {
        guard !ibis_native_paste_granted() else { return granted() }
        ibis_native_request_paste_access()
        if let pane = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility") {
            NSWorkspace.shared.open(pane)
        }
        let card = panel ?? makePanel()
        panel = card
        place(card.window, naturalSize: card.naturalSize)
        card.window.orderFrontRegardless()
        watch?.cancel()
        watch = Task { [weak self] in
            for _ in 0 ..< 600 {
                try? await Task.sleep(for: .milliseconds(500))
                guard let self, !Task.isCancelled else { return }
                if ibis_native_paste_granted() {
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
        let card = makePanel(appURL: URL(fileURLWithPath: "/Applications/Ibis.app"))
        panel = card
        let area = screen.visibleFrame
        card.window.setFrameOrigin(NSPoint(x: area.midX - card.naturalSize.width / 2,
                                           y: area.midY - card.naturalSize.height / 2))
        card.window.orderFrontRegardless()
        return card.window
    }

    private func makePanel(appURL: URL = Bundle.main.bundleURL) -> (window: NSPanel, naturalSize: NSSize) {
        let host = NSHostingView(rootView: PermissionCard(appURL: appURL, close: { [weak self] in self?.close() }))
        host.safeAreaRegions = []
        let size = host.fittingSize
        let panel = NSPanel(contentRect: NSRect(origin: .zero, size: size),
                            styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        panel.isFloatingPanel = true
        panel.level = .floating
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.hidesOnDeactivate = false
        panel.isMovableByWindowBackground = true
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        panel.contentView = SystemGlass(content: host, corner: 22)
        panel.setAccessibilityLabel(PickerWords.text(.accessTitle, PermissionCard.appName))
        return (panel, size)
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

struct PermissionCard: View {
    static let appName = Bundle.main.object(forInfoDictionaryKey: "CFBundleDisplayName") as? String
        ?? Bundle.main.object(forInfoDictionaryKey: "CFBundleName") as? String
        ?? PickerWords.text(.app)
    var appURL = Bundle.main.bundleURL
    var reveal: (URL) -> Void = { NSWorkspace.shared.activateFileViewerSelecting([$0]) }
    let close: () -> Void

    var appFile: String { appURL.lastPathComponent }

    var displayFolderPath: String {
        let path = appURL.deletingLastPathComponent().path
        // Keep the slash-separated components in left-to-right order while each
        // folder name follows its own writing direction.
        let components = path.unicodeScalars.split(separator: "/", omittingEmptySubsequences: false)
            .map { $0.isEmpty ? "" : "\u{2068}\(String($0))\u{2069}" }
        return "\u{2066}\(components.joined(separator: "/"))\u{2069}"
    }

    var body: some View {
        let path = displayFolderPath
        let grid = PickerGrid(s: 1)
        VStack(alignment: .leading, spacing: 10) {
            Text(PickerWords.text(.accessTitle, Self.appName))
                .pickerText(.panelTitle, grid)
                .padding(.trailing, 20)
            Text(PickerWords.text(.accessAdd, appFile))
                .pickerText(.body, grid)
            Text(verbatim: path)
                .pickerText(.quiet, grid)
                .monospaced()
                .lineLimit(2)
                .truncationMode(.middle)
                .help(path)
            Button(PickerWords.text(.showInFinder), action: showAppInFinder)
                .buttonStyle(.link)
                .pickerText(.body, grid)
            Text(PickerWords.text(.accessWait, Self.appName))
                .pickerText(.quiet, grid)
        }
        .fixedSize(horizontal: false, vertical: true)
        .frame(width: 252, alignment: .leading)
        .padding(.horizontal, 16)
        .padding(.vertical, 18)
        .overlay(alignment: .topTrailing) {
            Button(action: close) { Image(systemName: "xmark") }
                .buttonStyle(.borderless)
                .controlSize(.small)
                .padding(10)
                .keyboardShortcut(.cancelAction)
                .accessibilityLabel(PickerWords.text(.closeWindow))
        }
    }

    func showAppInFinder() { reveal(appURL) }
}
