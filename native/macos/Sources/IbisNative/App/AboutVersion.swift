import Foundation

enum AboutVersion {
    static func line(_ info: [String: Any] = Bundle.main.infoDictionary ?? [:]) -> String? {
        guard let version = info["CFBundleShortVersionString"] as? String,
              let build = (info["IbisBuildCommit"] ?? info["CFBundleVersion"]) as? String else { return nil }
        return "\(version) (\(build))"
    }
}
