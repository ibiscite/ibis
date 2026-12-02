import AppKit
import CIbisNative

/// The shell's part of Copy Diagnostics. The engine renders the one report;
/// these are the facts only the app knows, all codes, flags and identifiers.
enum Diagnostics {
    /// The latest deliveries of this run, newest first: the app's bundle id and
    /// how the delivery ended, never the citation. Memory only. App versions
    /// are looked up when a report is made, never while delivering.
    struct DeliveryLog {
        /// The engine keeps as many (`MAX_DELIVERIES`); more would be cut there.
        static let limit = 20
        private(set) var entries: [DeliveryFact] = []

        mutating func record(app: String?, result: IbisDelivery?) {
            entries.insert(DeliveryFact(app: app ?? "none", appVersion: nil, outcome: Diagnostics.outcome(result)), at: 0)
            entries = Array(entries.prefix(Self.limit))
        }

        func withVersions(_ version: (String) -> String? = Diagnostics.version(of:)) -> [DeliveryFact] {
            var versions: [String: String?] = [:]
            return entries.map { entry in
                let found = versions[entry.app] ?? version(entry.app)
                versions[entry.app] = found
                return DeliveryFact(app: entry.app, appVersion: found, outcome: entry.outcome)
            }
        }
    }

    static func outcome(_ result: IbisDelivery?) -> DeliveryOutcome {
        switch result {
        case IbisPasted: .pasted
        case IbisCopied: .copied
        case IbisPasteOff: .pasteOff
        case IbisNoTarget: .noTarget
        case IbisCopyOnly: .copyOnly
        case IbisTargetChanged: .targetChanged
        case IbisSecureField: .secureField
        case IbisSecureInput: .secureInput
        case IbisPasteUnavailable: .pasteUnavailable
        case IbisNoPermission: .noPermission
        case IbisAccessibilityRequired: .accessibilityRequired
        case IbisSelectionNotShown: .selectionNotShown
        case IbisClipboardChanged: .clipboardChanged
        default: .failed
        }
    }

    /// The installed version of the app with this bundle id, if it says.
    static func version(of bundle: String) -> String? {
        guard let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundle) else { return nil }
        return Bundle(url: url)?.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String
    }

    /// Why no engine could be reached, as a code: the case of a `DaemonError`,
    /// otherwise the error's domain and number. Never its message, which can name a path.
    static func connectionCode(_ error: any Error) -> String {
        if let error = error as? DaemonError { return String(describing: error) }
        let error = error as NSError
        return "\(error.domain).\(error.code)"
    }

    /// When no engine answers, the facts the app holds, in the report's own lines.
    static func unreachable(_ facts: ShellFacts) -> String {
        func flag(_ value: Bool?, _ yes: String, _ no: String) -> String {
            value.map { $0 ? yes : no } ?? "unknown"
        }
        return [
            "Ibis diagnostics",
            "engine: unreachable",
            "app: macos \(facts.appVersion) build \(facts.appBuild), system \(facts.osVersion)",
            "last connection error: \(facts.lastConnectionError ?? "none")",
            "paste permission: \(flag(facts.pastePermission, "granted", "not granted"))",
            "secure input: \(flag(facts.secureInput, "on", "off"))",
            "shortcut: \(flag(facts.shortcutRegistered, "registered", "not registered"))",
            "",
        ].joined(separator: "\n")
    }

    static var osVersion: String {
        let version = ProcessInfo.processInfo.operatingSystemVersion
        return "\(version.majorVersion).\(version.minorVersion).\(version.patchVersion)"
    }

    /// What this app knows now; the engine client adds its connection and deliveries.
    @MainActor
    static func facts(shortcutRegistered: Bool, updates: UpdateFacts?) -> ShellFacts {
        let info = Bundle.main.infoDictionary
        return ShellFacts(appBuild: info?["CFBundleVersion"] as? String ?? "unknown",
                          appVersion: info?["CFBundleShortVersionString"] as? String ?? "unknown",
                          deliveries: nil,
                          lastConnectionError: nil,
                          osVersion: osVersion,
                          pastePermission: PermissionHelper.shared.isGranted,
                          secureInput: PermissionHelper.shared.secureInputEnabled,
                          shortcutRegistered: shortcutRegistered,
                          system: .macos,
                          updates: updates)
    }

    @MainActor
    static func copy(_ text: String, to pasteboard: NSPasteboard = .general) {
        pasteboard.clearContents()
        pasteboard.setString(text, forType: .string)
    }
}

extension UpdateFacts {
    /// Whether an update waits, the updater's last failure and whether the
    /// paste permission survived the last update, as the updater recorded them.
    @MainActor
    static func current(staged: Bool, defaults: UserDefaults = .standard) -> UpdateFacts {
        let milliseconds = { (date: Date) in UInt64(max(0, date.timeIntervalSince1970 * 1000)) }
        let failure = StagedUpdate.lastFailure(defaults: defaults).map {
            UpdateFailure(atMs: milliseconds($0.date), code: Int64($0.code), domain: $0.domain)
        }
        let grant = UpdateRelaunch.lastGrantCheck(defaults: defaults).map {
            UpdateGrantCheck(after: $0.after, atMs: milliseconds($0.date), before: $0.before,
                             fromBuild: $0.fromBuild, toBuild: $0.toBuild)
        }
        return UpdateFacts(lastFailure: failure, lastGrantCheck: grant, staged: staged)
    }
}

extension ShellFacts {
    func with(connectionError: String?, deliveries: [DeliveryFact]) -> ShellFacts {
        ShellFacts(appBuild: appBuild, appVersion: appVersion, deliveries: deliveries,
                   lastConnectionError: connectionError, osVersion: osVersion, pastePermission: pastePermission,
                   secureInput: secureInput, shortcutRegistered: shortcutRegistered, system: system, updates: updates)
    }
}
