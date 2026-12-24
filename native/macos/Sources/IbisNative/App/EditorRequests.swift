import Foundation

/// One desktop subscription for the editor endpoint, the AI review menu and project additions.
@MainActor
final class EditorRequests {
    private let engine: EngineClient
    private let open: @MainActor (String) -> Bool
    private let ended: @MainActor (String) -> Void
    private var task: Task<Void, Never>?

    init(engine: EngineClient, open: @escaping @MainActor (String) -> Bool,
         ended: @escaping @MainActor (String) -> Void) {
        self.engine = engine
        self.open = open
        self.ended = ended
    }

    func start(sync: @escaping @MainActor (Bool) -> Void,
               additions: @escaping @MainActor (AiAdditionState) -> Void = { _ in },
               project: @escaping @MainActor (ProjectAppendUndo?, [ProjectOpenReference], ProjectNotice?) -> Void = { _, _, _ in }) {
        guard task == nil else { return }
        task = Task { [engine, open, ended] in
            var shown: String?
            while !Task.isCancelled {
                do {
                    for try await event in try await engine.desktopChanges() {
                        guard !Task.isCancelled else { break }
                        switch event {
                        case let .editor(request):
                            if let previous = shown, previous != request {
                                ended(previous)
                                shown = nil
                            }
                            if let request, shown == nil, open(request) { shown = request }
                        case let .aiAdditions(state): additions(state)
                        case let .projectAdditions(notice, open, undo): project(undo, open, notice)
                        case let .syncAttention(needed): sync(needed)
                        default: break
                        }
                    }
                } catch {
                    if let shown { ended(shown) }
                    shown = nil
                }
                await engine.closeDesktop()
                if !Task.isCancelled { try? await Task.sleep(for: .seconds(2)) }
            }
        }
    }

    func stop() {
        task?.cancel()
        task = nil
    }
}
