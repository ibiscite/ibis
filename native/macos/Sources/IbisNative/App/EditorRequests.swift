import Foundation

/// Waits, on a connection of its own, for an editor's Cite as You Write
/// request and opens the picker for it. While it waits the engine may listen
/// for editors; when the app quits, the port closes with the connection.
@MainActor
final class EditorRequests {
    private let engine: EngineClient
    private let open: @MainActor (UInt64) -> Void
    private let ended: @MainActor (UInt64) -> Void
    private var task: Task<Void, Never>?

    init(engine: EngineClient, open: @escaping @MainActor (UInt64) -> Void,
         ended: @escaping @MainActor (UInt64) -> Void) {
        self.engine = engine
        self.open = open
        self.ended = ended
    }

    func start() {
        guard task == nil else { return }
        task = Task { [engine, open, ended] in
            var generation: UInt64 = 0
            var shown: UInt64?
            while !Task.isCancelled {
                do {
                    let heard = try await engine.waitForEditor(after: generation)
                    generation = heard.generation
                    let waiting = heard.waiting?.request
                    if let shown, shown != waiting { ended(shown) }
                    if let waiting, waiting != shown { open(waiting) }
                    shown = waiting
                } catch {
                    // A restarting engine answers again soon; one of the app's own never does.
                    generation = 0
                    if let shown { ended(shown) }
                    shown = nil
                    let pause: Duration = error is EngineClient.Rejected ? .seconds(60) : .seconds(2)
                    try? await Task.sleep(for: pause)
                }
            }
        }
    }

    func stop() {
        task?.cancel()
        task = nil
    }
}
