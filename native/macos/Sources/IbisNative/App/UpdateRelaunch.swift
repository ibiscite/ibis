import Foundation

enum UpdateRelaunch {
    private static let key = "pendingUpdateRelaunch.\(Bundle.main.bundleURL.resolvingSymlinksInPath().path)"
    private static let currentBuild = Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String

    static func mark(defaults: UserDefaults = .standard, build: String? = currentBuild, now: Date = .now) {
        guard let build else { return }
        defaults.set(["previousBuild": build, "date": now], forKey: key)
        // Sparkle can terminate this process before deferred writes reach the next one.
        defaults.synchronize()
    }

    static func consume(defaults: UserDefaults = .standard, build: String? = currentBuild, now: Date = .now) -> Bool {
        guard let marker = defaults.dictionary(forKey: key) else { return false }
        defaults.removeObject(forKey: key)
        defaults.synchronize()
        guard let build, let previousBuild = marker["previousBuild"] as? String, build != previousBuild,
              let date = marker["date"] as? Date else { return false }
        // A stale marker must not affect a later manual launch.
        return (0...300).contains(now.timeIntervalSince(date))
    }
}
