import Combine
import Foundation
import OSLog
import ServiceManagement

enum LoginItemStatus: Equatable {
    case off, on, needsApproval, unavailable

    init(_ status: SMAppService.Status) {
        switch status {
        // A fresh main bundle may report no record before its first registration.
        case .notRegistered, .notFound: self = .off
        case .enabled: self = .on
        case .requiresApproval: self = .needsApproval
        @unknown default: self = .unavailable
        }
    }

    var isOn: Bool { self == .on }

    var canToggle: Bool { self == .off || self == .on }
}

/// Login registration belongs to macOS. Never store a parallel preference.
@MainActor
final class LoginItem: ObservableObject {
    private let readStatus: () -> SMAppService.Status
    private let register: () throws -> Void
    private let unregister: () throws -> Void
    @Published private(set) var status = LoginItemStatus.unavailable
    @Published private(set) var refused = false

    convenience init() {
        let service = SMAppService.mainApp
        self.init(readStatus: { service.status }, register: service.register, unregister: service.unregister)
    }

    init(readStatus: @escaping () -> SMAppService.Status, register: @escaping () throws -> Void,
         unregister: @escaping () throws -> Void) {
        self.readStatus = readStatus
        self.register = register
        self.unregister = unregister
    }

    func refresh() {
        let actual = LoginItemStatus(readStatus())
        if actual != status { refused = false }
        status = actual
    }

    func setEnabled(_ enabled: Bool) {
        refresh()
        if enabled {
            guard status == .off else { return }
        } else {
            guard status == .on || status == .needsApproval else { return }
        }
        var failed = false
        do {
            if enabled { try register() } else { try unregister() }
        } catch {
            failed = true
            Self.log.error("Open at Login \(enabled ? "on" : "off", privacy: .public) failed: \(error.localizedDescription, privacy: .public)")
        }
        settle(enabled, failed: failed, retries: failed ? 0 : 3)
    }

    /// The actual state also accounts for races and an outstanding approval. macOS can
    /// report the old state for a moment after a change, so a change that did not throw
    /// is read again before the switch shows it as refused.
    private func settle(_ enabled: Bool, failed: Bool, retries: Int) {
        status = LoginItemStatus(readStatus())
        let reached = enabled ? status == .on || status == .needsApproval : status == .off
        guard !reached, retries > 0 else {
            refused = !reached
            return
        }
        Task { @MainActor [weak self] in
            try? await Task.sleep(for: .milliseconds(250))
            self?.settle(enabled, failed: failed, retries: retries - 1)
        }
    }

    private static let log = Logger(subsystem: "org.ibiscite.ibis", category: "login-item")

    /// Open at Login is on by default: a fresh install registers once, before Welcome
    /// shows, so closing Welcome early still leaves it on. macOS holds the choice after
    /// that; the marker only stops the default from undoing a later "off".
    static let defaultAppliedKey = "openAtLoginDefaultApplied"

    var canResetToDefault: Bool { status == .off }

    func resetToDefault() { setEnabled(true) }

    func recommendedState(_ outcomes: SettingsRecommendedState?) -> RecommendedState? {
        guard !refused else { return outcomes?.loginUnconfirmed }
        switch status {
        case .on: return outcomes?.loginOn
        case .off: return outcomes?.loginOff
        case .needsApproval, .unavailable: return outcomes?.loginUnconfirmed
        }
    }

    func applyDefaultOnce(defaults: PreferenceStore = UserDefaults.standard) {
        guard defaults.integer(forKey: Self.defaultAppliedKey) == 0 else { return }
        defaults.set(1, forKey: Self.defaultAppliedKey)
        resetToDefault()
    }

    func openSystemSettings() { SMAppService.openSystemSettingsLoginItems() }
}
