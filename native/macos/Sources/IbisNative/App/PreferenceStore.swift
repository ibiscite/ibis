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
