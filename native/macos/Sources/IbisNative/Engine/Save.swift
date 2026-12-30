import Synchronization

/// One request of any window that may change something, from the moment it is
/// made until its answer. Quit waits for it. Let go without an answer, it failed.
final class Save: Sendable {
    private static let count = Mutex((underWay: 0, failed: 0))
    private let answered = Mutex(false)

    static var underWay: Bool { count.withLock { $0.underWay > 0 } }
    /// How many failed so far: Ibis stays open when one fails while Quit waits.
    static var failed: Int { count.withLock { $0.failed } }

    init() { Self.count.withLock { $0.underWay += 1 } }

    func end() { answered.withLock { $0 = true } }

    deinit {
        let failed = !answered.withLock { $0 }
        Self.count.withLock {
            $0.underWay -= 1
            if failed { $0.failed += 1 }
        }
    }
}
