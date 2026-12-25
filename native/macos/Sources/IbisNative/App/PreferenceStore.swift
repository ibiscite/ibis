import Foundation

protocol PreferenceStore {
    func object(forKey key: String) -> Any?
    func dictionary(forKey key: String) -> [String: Any]?
    func integer(forKey key: String) -> Int
    func set(_ value: Any?, forKey key: String)
    func removeObject(forKey key: String)
    @discardableResult func synchronize() -> Bool
}

extension UserDefaults: PreferenceStore {}

/// Preferences that are gone when Ibis quits.
final class MemoryPreferences: PreferenceStore {
    private var values: [String: Any] = [:]

    func object(forKey key: String) -> Any? { values[key] }
    func dictionary(forKey key: String) -> [String: Any]? { values[key] as? [String: Any] }
    func integer(forKey key: String) -> Int { values[key] as? Int ?? 0 }
    func set(_ value: Any?, forKey key: String) { values[key] = value }
    func removeObject(forKey key: String) { values[key] = nil }
    func synchronize() -> Bool { true }
}

enum OwnPreferences {
    /// What Ibis itself remembers. A test build shares its bundle identifier, and so
    /// its preferences, with the person's Ibis: a test profile keeps its own in memory.
    static let forTests = ["1", "shots"].contains(ProcessInfo.processInfo.environment["IBIS_TEST_PROFILE"])
    nonisolated(unsafe) static let store: PreferenceStore = forTests ? MemoryPreferences() : UserDefaults.standard
}
