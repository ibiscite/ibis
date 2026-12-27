import AppKit
import CIbisNative

/// The first request uses the system prompt. Only a deliberate request in
/// Settings or the menu can show recovery instructions after that.
@MainActor
final class PermissionHelper {
    static let shared = PermissionHelper()
    /// Kept across launches, so declining at a paste is remembered.
    private static let askedKey = "pasteAccessAsked"
    private let defaults: PreferenceStore
    private let grantCheck: () -> Bool
    private let requestAccess: () -> Void
    private(set) var isShowing = false

    init(defaults: PreferenceStore = OwnPreferences.store,
         granted: @escaping () -> Bool = { ibis_native_full_paste_granted() },
         requestAccess: @escaping () -> Void = { ibis_native_request_paste_access() }) {
        self.defaults = defaults
        self.grantCheck = granted
        self.requestAccess = requestAccess
    }

    var isGranted: Bool { grantCheck() }
    /// Whether the person has been asked for access, at paste time or in Settings.
    var asked: Bool { defaults.integer(forKey: Self.askedKey) != 0 }
    /// The person saw why Ibis asks and chose: no paste asks again on its own.
    func recordAsked() { defaults.set(1, forKey: Self.askedKey) }
    var secureInputEnabled: Bool { ibis_native_secure_input_enabled() }

    func show(ifEnabled enabled: Bool = true) {
        guard enabled, !isShowing, !isGranted else { return }
        // The list has no Ibis to turn on until macOS has asked once.
        guard asked else { return requestOnce() }
        let alert = Self.alert()
        isShowing = true
        recordAsked()
        NSApp.activate()
        let answer = alert.runModal()
        isShowing = false
        guard answer == .alertFirstButtonReturn else { return }
        if Self.usesProtectionOverride {
            // The Accessibility pane no longer lists Ibis on these systems.
            if let settings = NSWorkspace.shared.urlForApplication(withBundleIdentifier: "com.apple.systempreferences") {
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

    static let appName = Bundle.main.object(forInfoDictionaryKey: "CFBundleDisplayName") as? String
        ?? Bundle.main.object(forInfoDictionaryKey: "CFBundleName") as? String
        ?? PickerWords.text(.app)

    private nonisolated static var usesProtectionOverride: Bool {
        if #available(macOS 27.3, *) { return true }
        return false
    }

    static func alert(protectionOverride: Bool = usesProtectionOverride) -> NSAlert {
        let alert = NSAlert()
        alert.messageText = PickerWords.text(.accessTitle, appName)
        alert.informativeText = protectionOverride
            ? PickerWords.text(.accessOverride, appName)
            : PickerWords.text(.accessWhy, appName) + " " + PickerWords.text(.accessReadd, appName)
        alert.addButton(withTitle: PickerWords.text(.openSystemSettings))
        alert.addButton(withTitle: PickerWords.text(.cancel))
        return alert
    }
}
