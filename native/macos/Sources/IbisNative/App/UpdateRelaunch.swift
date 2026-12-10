import CIbisNative
import Foundation

enum UpdateRelaunch {
    /// Whether macOS kept Ibis's Accessibility grant across an update. Kept for
    /// diagnostics; `before` is nil when the build that updated did not record it.
    struct GrantCheck: Equatable {
        let fromBuild: String
        let toBuild: String
        let before: Bool?
        let after: Bool
        let date: Date

        var lost: Bool { before == true && !after }
    }

    static let markerKey = "pendingUpdateRelaunch.\(Bundle.main.bundleURL.resolvingSymlinksInPath().path)"
    private static let grantKey = "lastUpdateGrant"
    private static let currentBuild = Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String

    static func mark(defaults: PreferenceStore = UserDefaults.standard, build: String? = currentBuild, now: Date = .now,
                     granted: Bool = ibis_native_paste_granted()) {
        guard let build else { return }
        defaults.set(["previousBuild": build, "date": now, "granted": granted], forKey: markerKey)
        // Sparkle can terminate this process before deferred writes reach the next one.
        defaults.synchronize()
    }

    /// The grant check when this launch follows an update, otherwise nil.
    static func consume(defaults: PreferenceStore = UserDefaults.standard, build: String? = currentBuild, now: Date = .now,
                        granted: @autoclosure () -> Bool = ibis_native_paste_granted()) -> GrantCheck? {
        guard let marker = defaults.dictionary(forKey: markerKey) else { return nil }
        defaults.removeObject(forKey: markerKey)
        defaults.synchronize()
        guard let build, let previousBuild = marker["previousBuild"] as? String, build != previousBuild,
              let date = marker["date"] as? Date,
              // A stale marker must not affect a later manual launch.
              (0...300).contains(now.timeIntervalSince(date)) else { return nil }
        let check = GrantCheck(fromBuild: previousBuild, toBuild: build, before: marker["granted"] as? Bool,
                               after: granted(), date: now)
        var record: [String: Any] = ["fromBuild": check.fromBuild, "toBuild": check.toBuild,
                                     "after": check.after, "date": check.date]
        record["before"] = check.before
        defaults.set(record, forKey: grantKey)
        return check
    }

    static func lastGrantCheck(defaults: PreferenceStore = UserDefaults.standard) -> GrantCheck? {
        guard let record = defaults.dictionary(forKey: grantKey), let fromBuild = record["fromBuild"] as? String,
              let toBuild = record["toBuild"] as? String, let after = record["after"] as? Bool,
              let date = record["date"] as? Date else { return nil }
        return GrantCheck(fromBuild: fromBuild, toBuild: toBuild, before: record["before"] as? Bool, after: after, date: date)
    }
}
