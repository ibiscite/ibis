import AppKit
import CIbisNative

/// The first request uses the system prompt. Later pastes only copy.
/// Explicit recovery and the update check can show the guide.
@MainActor
final class PermissionHelper: NSObject, NSWindowDelegate {
    static let shared = PermissionHelper()
    /// Kept across launches, so declining at a paste is remembered.
    private static let askedKey = "pasteAccessAsked"
    private let defaults: PreferenceStore
    private let grantCheck: () -> Bool
    private let requestAccess: () -> Void
    private let anyAccess: () -> Bool
    private let openSettings: @MainActor () -> Void
    private let pollCount: Int
    private(set) var guide: PermissionGuide?
    private(set) var watch: Task<Void, Never>?
    var isShowing: Bool { guide != nil }

    init(defaults: PreferenceStore = OwnPreferences.store,
         granted: @escaping () -> Bool = { ibis_native_full_paste_granted() },
         requestAccess: @escaping () -> Void = { ibis_native_request_paste_access() },
         anyAccess: @escaping () -> Bool = { ibis_native_paste_granted() },
         openSettings: @escaping @MainActor () -> Void = { PermissionHelper.openSystemSettings() },
         pollCount: Int = 120) {
        self.defaults = defaults
        self.grantCheck = granted
        self.requestAccess = requestAccess
        self.anyAccess = anyAccess
        self.openSettings = openSettings
        self.pollCount = pollCount
    }

    var isGranted: Bool { grantCheck() }
    /// Whether the person has been asked for access, at paste time or in Settings.
    var asked: Bool { defaults.integer(forKey: Self.askedKey) != 0 }
    /// The person saw why Ibis asks and chose: no paste asks again on its own.
    func recordAsked() { defaults.set(1, forKey: Self.askedKey) }
    var secureInputEnabled: Bool { ibis_native_secure_input_enabled() }

    func show(ifEnabled enabled: Bool = true) {
        guard enabled else { return }
        if isShowing {
            refresh()
            guide?.orderFrontRegardless()
            return
        }
        guard !isGranted else { return }
        // The list has no Ibis to turn on until macOS has asked once.
        guard asked else { return requestOnce() }

        let panel = PermissionGuide()
        guide = panel
        panel.delegate = self
        panel.open.target = self
        panel.open.action = #selector(openPane)
        panel.showAccess(limited: anyAccess())
        panel.placeAtEdge()
        panel.orderFrontRegardless()
        NSWorkspace.shared.notificationCenter.addObserver(self, selector: #selector(switchedApp),
            name: NSWorkspace.didActivateApplicationNotification, object: nil)
        watchGrant()
    }

    func windowWillClose(_ notification: Notification) {
        guard notification.object as? NSWindow === guide else { return }
        NSWorkspace.shared.notificationCenter.removeObserver(self)
        watch?.cancel()
        watch = nil
        guide = nil
    }

    @objc private func openPane() {
        refresh()
        guard isShowing else { return }
        watchGrant(placingGuide: true)
        openSettings()
    }

    // Keep the guide after the bounded wait. Even a late grant is noticed
    // when leaving Settings, without a timer running for the rest of the day.
    @objc private func switchedApp(_ notification: Notification) { refresh() }

    private func refresh() {
        guard let guide else { return }
        if isGranted { guide.close() }
        else { guide.showAccess(limited: anyAccess()) }
    }

    private func watchGrant(placingGuide: Bool = false) {
        watch?.cancel()
        watch = Task { [weak self, pollCount] in
            for tick in 0 ..< pollCount {
                do { try await Task.sleep(for: .seconds(1)) } catch { return }
                guard let self, !Task.isCancelled else { return }
                refresh()
                // Give Settings a moment to put its window on screen, then leave
                // the guide wherever the person moves it.
                if placingGuide && tick == 0 { guide?.placeBesideSettings() }
            }
            if !Task.isCancelled { self?.watch = nil }
        }
    }

    static let settingsBundle = "com.apple.systempreferences"

    private static func openSystemSettings() {
        if Self.usesProtectionOverride {
            // The Accessibility pane no longer lists Ibis on these systems.
            if let settings = NSWorkspace.shared.urlForApplication(withBundleIdentifier: settingsBundle) {
                NSWorkspace.shared.openApplication(at: settings, configuration: .init())
            }
        } else if let pane = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility") {
            NSWorkspace.shared.open(pane)
        }
    }

    /// Called after the first setup is saved, or at a later paste when setup
    /// was skipped. Declining the system prompt leaves manual paste available.
    func requestOnce(ifEnabled enabled: Bool = true) {
        guard enabled, !asked, !isGranted else { return }
        recordAsked()
        requestAccess()
    }

    /// Review captures never query permissions or open Settings.
    func showForReview() -> NSWindow {
        let panel = PermissionGuide()
        guide = panel
        panel.delegate = self
        panel.center()
        panel.orderFrontRegardless()
        return panel
    }

    static let appName = Bundle.main.object(forInfoDictionaryKey: "CFBundleDisplayName") as? String
        ?? Bundle.main.object(forInfoDictionaryKey: "CFBundleName") as? String
        ?? PickerWords.text(.app)

    private nonisolated static var usesProtectionOverride: Bool {
        if #available(macOS 27.3, *) { return true }
        return false
    }

    static func instructions(protectionOverride: Bool = usesProtectionOverride) -> String {
        protectionOverride
            ? PickerWords.text(.accessOverride, appName)
            : PickerWords.text(.accessWhy, appName) + "\n\n" + PickerWords.text(.accessReadd, appName)
    }
}

@MainActor
final class PermissionGuide: NSPanel {
    let open = NSButton(title: PickerWords.text(.openSystemSettings), target: nil, action: nil)
    let access = NSTextField(wrappingLabelWithString: PickerWords.text(.pickerNativeSettingsPasteAccessNeeded))
    let done = NSButton(title: PickerWords.text(.done), target: nil, action: #selector(performClose(_:)))

    init() {
        super.init(contentRect: .zero, styleMask: [.titled, .closable, .nonactivatingPanel, .utilityWindow],
                   backing: .buffered, defer: false)
        title = PickerWords.text(.accessTitle, PermissionHelper.appName)
        isReleasedWhenClosed = false
        hidesOnDeactivate = false
        becomesKeyOnlyIfNeeded = true
        isMovableByWindowBackground = true
        level = .floating
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        let instructions = NSTextField(wrappingLabelWithString: PermissionHelper.instructions())
        instructions.preferredMaxLayoutWidth = MacLayout.popoverWidth
        access.preferredMaxLayoutWidth = MacLayout.popoverWidth
        access.textColor = .secondaryLabelColor
        done.target = self
        done.keyEquivalent = "\u{1b}"
        let buttons = NSStackView(views: [done, open])
        let stack = NSStackView(views: [instructions, access, buttons])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = DesignTokens.gapGroup
        let inset = DesignTokens.gapSection
        stack.edgeInsets = NSEdgeInsets(top: inset, left: inset, bottom: inset, right: inset)
        contentView = stack
        defaultButtonCell = open.cell as? NSButtonCell
        setContentSize(stack.fittingSize)
    }

    func showAccess(limited: Bool) {
        let label = PickerWords.text(limited ? .pickerNativeSettingsPasteLimited : .pickerNativeSettingsPasteAccessNeeded)
        guard access.stringValue != label, let contentView else { return }
        access.stringValue = label
        setContentSize(contentView.fittingSize)
    }

    func placeBesideSettings() {
        guard let app = NSWorkspace.shared.frontmostApplication,
              app.bundleIdentifier == PermissionHelper.settingsBundle,
              let bounds = PickerPlacement.visibleWindow(of: app) else { return }
        let anchor = PickerPlacement.flipped(bounds)
        let screens = NSScreen.screens
        guard let index = PanelPlacement.displayIndex(for: anchor, in: screens.map(\.frame)) else { return }
        let placement = PanelPlacement.beside(size: frame.size, anchor: anchor, within: screens[index].visibleFrame)
        setFrameOrigin(placement.origin)
    }

    func placeAtEdge() {
        guard let area = NSScreen.main?.visibleFrame else { return }
        setFrameTopLeftPoint(NSPoint(x: area.minX + DesignTokens.gapSection, y: area.maxY - DesignTokens.gapSection))
    }
}
