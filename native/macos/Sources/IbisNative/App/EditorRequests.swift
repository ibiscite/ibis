import Foundation

/// Keeps the editor wait off the interactive picker connection.
@MainActor
final class EditorRequests {
    private let engine: EngineClient
    private let open: @MainActor (UInt64) -> Bool
    private let ended: @MainActor (UInt64) -> Void
    private var task: Task<Void, Never>?

    init(engine: EngineClient, open: @escaping @MainActor (UInt64) -> Bool,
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
                    let reply = try await engine.waitForEditor(after: generation)
                    guard !Task.isCancelled else { break }
                    let changed = generation != reply.generation
                    generation = reply.generation
                    if changed, let previous = shown, previous != reply.request {
                        ended(previous)
                        shown = nil
                    }
                    if let request = reply.request, shown == nil, open(request) { shown = request }
                } catch {
                    guard !Task.isCancelled else { break }
                    if let shown { ended(shown) }
                    shown = nil
                    generation = 0
                    let pause: Duration = error is EngineClient.Rejected ? .seconds(60) : .seconds(2)
                    try? await Task.sleep(for: pause)
                }
            }
            await engine.closeEditorWait()
        }
    }

    func stop() {
        task?.cancel()
        task = nil
    }
}
