import CIbisNative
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
        // A test keeps the answer to itself and leaves the Mac's own login items alone.
        guard (ProcessInfo.processInfo.environment["IBIS_TEST_PROFILE"] ?? "0") == "0" else {
            var status = SMAppService.Status.notRegistered
            self.init(readStatus: { status }, register: { status = .enabled }, unregister: { status = .notRegistered })
            return
        }
        guard ibis_native_may_touch_own() else {
            // A test build shares its bundle identifier with the person's own Ibis.
            struct TestBuild: Error {}
            self.init(readStatus: { .notRegistered }, register: { throw TestBuild() }, unregister: { throw TestBuild() })
            return
        }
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

    var canResetToDefault: Bool { status == .off }

    func resetToDefault() { setEnabled(true) }

    func openSystemSettings() { SMAppService.openSystemSettingsLoginItems() }
}
