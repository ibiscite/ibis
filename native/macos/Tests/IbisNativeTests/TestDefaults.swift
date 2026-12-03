import XCTest

extension XCTestCase {
    func makeTestDefaults() throws -> UserDefaults {
        let suite = "IbisNativeTests.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        addTeardownBlock {
            defaults.removePersistentDomain(forName: suite)
        }
        return defaults
    }
}
