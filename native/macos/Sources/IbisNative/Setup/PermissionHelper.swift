import AppKit
import ApplicationServices
import CIbisNative

/// macOS lets no app switch on its own Accessibility access. Welcome never asks:
/// the first paste that needs it shows the system's own prompt, at the moment it matters.
/// Once asked, by either, a paste only copies and says so: Settings, the menu
/// bar, the picker's Turn On Pasting and an update that lost the grant show one
/// alert that says why and opens the list. After the list opens, a small guide
/// beside it shows what to turn on.
@MainActor
final class PermissionHelper {
    static let shared = PermissionHelper()
    /// Kept across launches, so declining at a paste is remembered.
    private static let askedKey = "pasteAccessAsked"
    private let defaults: PreferenceStore
    private let grantCheck: () -> Bool
    private let listedCheck: () -> Bool
    private let requestAccess: () -> Void
    private var watch: Task<Void, Never>?
    private let guide = PermissionGuide()
    private var alertShowing = false
    /// Busy from the alert until the guide closes: an update waits rather than
    /// restart Ibis in the middle of setup.
    var isShowing: Bool { alertShowing || guide.isOpen }

    init(defaults: PreferenceStore = UserDefaults.standard,
         granted: @escaping () -> Bool = { ibis_native_paste_granted() },
         listed: @escaping () -> Bool = { AXIsProcessTrusted() },
         requestAccess: @escaping () -> Void = { ibis_native_request_paste_access() }) {
        self.defaults = defaults
        self.grantCheck = granted
        self.listedCheck = listed
        self.requestAccess = requestAccess
    }

    var isGranted: Bool { grantCheck() }
    /// Whether the person has been asked for access, here or in Welcome.
    var asked: Bool { defaults.integer(forKey: Self.askedKey) != 0 }
    /// The person saw why Ibis asks and chose: no paste asks again on its own.
    func recordAsked() { defaults.set(1, forKey: Self.askedKey) }
    var secureInputEnabled: Bool { ibis_native_secure_input_enabled() }

    func show(ifEnabled enabled: Bool = true, granted: @escaping @MainActor () -> Void = {}) {
        guard enabled, !alertShowing else { return }
        guard !isGranted else { return granted() }
        let alert = Self.alert()
        alertShowing = true
        recordAsked()
        NSApp.activate()
        let answer = alert.runModal()
        alertShowing = false
        guard answer == .alertFirstButtonReturn else { return }
        if let pane = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility") {
            NSWorkspace.shared.open(pane)
        }
        showGuide(granted: granted)
    }

    /// For a page that has already said why: open the list and the guide, no alert.
    func openList(granted: @escaping @MainActor () -> Void = {}) {
        guard !isGranted else { return granted() }
        recordAsked()
        if let pane = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility") {
            NSWorkspace.shared.open(pane)
        }
        showGuide(granted: granted)
    }

    /// The guide stays until access is granted, the wait ends or it is closed.
    func showGuide(granted: @escaping @MainActor () -> Void = {}) {
        guide.start()
        watchGrant(granted)
    }

    /// The first paste that needs access asks through the system prompt, unless
    /// the person was asked already; later ones only copy and say so.
    func showAtPaste() {
        guard !asked, !isGranted else { return }
        recordAsked()
        requestAccess()
        watchGrant {}
    }

    /// Shows the real alert for a review capture without asking for access.
    func showForReview() -> NSWindow {
        let alert = Self.alert()
        alert.layout()
        alert.window.level = .modalPanel
        // The review app is never active, and an alert's panel hides while its app is inactive.
        alert.window.hidesOnDeactivate = false
        alert.window.center()
        alert.window.orderFrontRegardless()
        return alert.window
    }

    static func alert() -> NSAlert {
        let alert = NSAlert()
        alert.messageText = PickerWords.text(.accessTitle, AppIconDrag.appName)
        alert.informativeText = PickerWords.text(.accessWhy, AppIconDrag.appName)
        alert.addButton(withTitle: PickerWords.text(.openSystemSettings))
        alert.addButton(withTitle: PickerWords.text(.cancel))
        return alert
    }

    /// The guide closes as soon as Ibis is on in the list. macOS can go on
    /// reporting the ⌘V half as off in a running app, so waiting for the whole
    /// grant left the guide open after the person had done everything.
    private func watchGrant(_ granted: @escaping @MainActor () -> Void) {
        watch?.cancel()
        watch = Task { [weak self] in
            var confirmed = false
            for _ in 0 ..< 600 {
                try? await Task.sleep(for: .milliseconds(500))
                guard let self, !Task.isCancelled else { return }
                if !confirmed, self.isGranted || self.listedCheck() {
                    confirmed = true
                    self.confirmListed()
                }
                if self.isGranted {
                    granted()
                    return
                }
            }
            self?.guide.close()
        }
    }

    /// The switch is on: the guide steps away with a tap and a small "Allowed".
    private func confirmListed() {
        let guided = guide.isOpen
        guide.close()
        NSHapticFeedbackManager.defaultPerformer.perform(.levelChange, performanceTime: .now)
        if guided { NoticeHUD.shared.show(PickerWords.text(.settingsPasteReady), kind: .confirmation) }
    }
}
