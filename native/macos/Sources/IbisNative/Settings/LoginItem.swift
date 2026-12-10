import Combine
import Foundation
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
        if enabled { try? register() }
        else { try? unregister() }
        // The actual state also accounts for races and an outstanding approval.
        status = LoginItemStatus(readStatus())
        refused = enabled ? status != .on && status != .needsApproval : status != .off
    }

    /// Open at Login is on by default: a fresh install registers once, before Welcome
    /// shows, so closing Welcome early still leaves it on. macOS holds the choice after
    /// that; the marker only stops the default from undoing a later "off".
    static let defaultAppliedKey = "openAtLoginDefaultApplied"

    func applyDefaultOnce(defaults: PreferenceStore = UserDefaults.standard) {
        guard defaults.integer(forKey: Self.defaultAppliedKey) == 0 else { return }
        defaults.set(1, forKey: Self.defaultAppliedKey)
        setEnabled(true)
    }

    func openSystemSettings() { SMAppService.openSystemSettingsLoginItems() }
}
