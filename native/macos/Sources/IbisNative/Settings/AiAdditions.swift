import AppKit
import SwiftUI

/// One native observer feeds the menu bar, Settings and the confirmation queue.
@MainActor
final class AiAdditions: ObservableObject {
    @Published private(set) var state: AiAdditionState?
    @Published private(set) var busy = false
    @Published private(set) var problem: String?
    private let engine: EngineClient
    private var polling: Task<Void, Never>?
    private var offset: UInt64 = 0
    private var response: (id: String, decision: AiAdditionDecision)?
    private var received: String?
    private var nextReceipt = ContinuousClock.now

    init(engine: EngineClient) {
        self.engine = engine
    }

    func start(updateMenu: @escaping (String, Int) -> Void,
               confirm: @escaping (AiAdditionConfirmation) async -> Bool?) {
        polling = Task { [weak self] in
            while !Task.isCancelled {
                if let self {
                    await refresh(updateMenu: updateMenu, confirm: confirm)
                }
                do { try await Task.sleep(for: .seconds(1)) } catch { return }
            }
        }
    }

    func stop() { polling?.cancel() }

    private func refresh(updateMenu: (String, Int) -> Void,
                         confirm: (AiAdditionConfirmation) async -> Bool?) async {
        guard let reply = try? await engine.systemAction(.init(action: .aiAdditions(offset: offset), file: nil,
                                                               language: PickerWords.language)),
              case let .aiAdditions(next) = reply else { return }
        if state != next {
            state = next
            updateMenu(next.label, Int(next.count))
        }
        if let receipt = next.receipt, receipt.id == received || ContinuousClock.now >= nextReceipt {
            if receipt.id != received {
                received = receipt.id
                nextReceipt = ContinuousClock.now.advanced(by: .seconds(7))
                NoticeHUD.shared.show(receipt.text, kind: .confirmation, undo: { [weak self] in
                    self?.review(.remove(id: receipt.id))
                })
            }
            try? await engine.changeReference(.reviewAiAddition(decision: .acknowledge(id: receipt.id)))
        }
        if !busy, let request = next.confirmation {
            busy = true
            defer { busy = false }
            if response?.id != request.id {
                guard let add = await confirm(request) else { return }
                response = (request.id, add ? .add(id: request.id) : .dontAdd(id: request.id))
            }
            if let response {
                await apply(.reviewAiAddition(decision: response.decision))
            }
        }
    }

    func page(_ offset: UInt64) { self.offset = offset }

    func review(_ decision: AiAdditionDecision) {
        Task { await change(.reviewAiAddition(decision: decision)) }
    }

    func authorizeZotero() {
        Task { await change(.authorizeZoteroAdds) }
    }

    private func change(_ request: SystemReferenceChange) async {
        guard !busy else { return }
        busy = true
        problem = nil
        defer { busy = false }
        await apply(request)
    }

    private func apply(_ request: SystemReferenceChange) async {
        do {
            try await engine.changeReference(request)
            problem = nil
        } catch {
            let text = pickerError(error)
            if problem != text { NoticeHUD.shared.show(text) }
            problem = text
        }
    }
}

struct AiAdditionsSettings: View {
    @ObservedObject var additions: AiAdditions

    var body: some View {
        if let state = additions.state {
            Section(PickerWords.text(.aiAdded)) {
                LabeledContent(state.label) {
                    if !state.unreviewed.isEmpty {
                        Button(PickerWords.text(.aiKeepAll)) {
                            additions.review(.keepAll)
                        }
                    }
                }
                ForEach(state.unreviewed, id: \.id) { entry in
                    LabeledContent {
                        HStack {
                            Button(PickerWords.text(.aiKeep)) { additions.review(.keep(id: entry.id)) }
                            Button(PickerWords.text(.aiRemove), role: .destructive) {
                                additions.review(.remove(id: entry.id))
                            }
                        }
                    } label: {
                        VStack(alignment: .leading, spacing: MacLayout.tightSpacing) {
                            Text(entry.title)
                            Text([entry.app, entry.library].joined(separator: " · "))
                                .macTextStyle(.subheadline).foregroundStyle(.secondary)
                        }
                    }
                }
                if state.previous != nil || state.next != nil {
                    HStack {
                        if let previous = state.previous {
                            Button(PickerWords.text(.aiReviewPrevious)) { additions.page(previous) }
                        }
                        if let next = state.next {
                            Button(PickerWords.text(.aiReviewNext)) { additions.page(next) }
                        }
                    }
                }
                if state.authorizeZotero {
                    Button(PickerWords.text(.aiAuthorizeZotero)) { additions.authorizeZotero() }
                }
                if let problem = additions.problem { Text(problem).foregroundStyle(.secondary) }
            }
            .disabled(additions.busy)
        }
    }
}
