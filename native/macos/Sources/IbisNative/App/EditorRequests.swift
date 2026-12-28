import Foundation

/// Only the current desktop offer can be used. A menu that was already
/// tracking (even with the same label) must never open its replacement.
struct QuoteOffers {
    struct Action {
        let id = UUID()
        let label: String
    }

    private var pending: (action: Action, offer: String)?
    var action: Action? { pending?.action }

    mutating func replace(_ offer: String?, label: String) {
        pending = offer.map { (Action(label: label), $0) }
    }

    mutating func take(_ id: UUID) -> PreviewOpenRequest? {
        guard let pending, pending.action.id == id else { return nil }
        self.pending = nil
        return PreviewOpenRequest(target: .quote(offer: pending.offer))
    }
}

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

    func start(additions: @escaping @MainActor (AiAdditionState?) -> Void = { _ in },
               quote: @escaping @MainActor (String?, String) -> Void = { _, _ in },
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
                        case let .quoteOffer(label, offer): quote(offer, label)
                        case let .aiAdditions(state): additions(state)
                        case let .projectAdditions(notice, open, undo): project(undo, open, notice)
                        default: break
                        }
                    }
                } catch {
                    if let shown { ended(shown) }
                    shown = nil
                }
                quote(nil, "")
                if !Task.isCancelled { additions(nil) }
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
