@testable import IbisNative

final class TestDefaults: PreferenceStore {
    private var values: [String: Any] = [:]

    func object(forKey key: String) -> Any? { values[key] }

    func dictionary(forKey key: String) -> [String: Any]? {
        values[key] as? [String: Any]
    }

    func integer(forKey key: String) -> Int {
        values[key] as? Int ?? 0
    }

    func set(_ value: Any?, forKey key: String) {
        values[key] = value
    }

    func removeObject(forKey key: String) {
        values.removeValue(forKey: key)
    }

    func synchronize() -> Bool { true }
}
