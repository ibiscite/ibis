import AppKit
import SwiftUI

/// One native observer feeds the menu bar, Settings and the confirmation queue.
@MainActor
final class AiAdditions: ObservableObject {
    @Published private(set) var state: AiAdditionState?
    @Published private(set) var busy = false
    @Published private(set) var problem: String?
    private let engine: EngineClient
    private let watcher: EngineClient
    private var watching: Task<Void, Never>?
    private var pageRead: Task<Void, Never>?
    private var receiptTask: Task<Void, Never>?
    private var confirmationTask: Task<Void, Never>?
    private var firstPage: AiAdditionState?
    private var offset: UInt64 = 0
    private var answered: String?
    private var received: String?
    private var nextReceipt = ContinuousClock.now

    init(engine: EngineClient) {
        self.engine = engine
        watcher = engine.separateConnection()
    }

    func start(updateMenu: @escaping (String, Int) -> Void,
               confirm: @escaping (AiAdditionConfirmation) async -> Bool?) {
        guard watching == nil else { return }
        watching = Task { [weak self, watcher] in
            var generation: UInt64 = 0
            while !Task.isCancelled {
                do {
                    let reply = try await watcher.waitForAiAdditions(after: generation)
                    guard let self, !Task.isCancelled else { break }
                    generation = reply.generation
                    guard let next = reply.snapshot else { continue }
                    firstPage = next
                    updateMenu(next.label, Int(next.count))
                    refreshPage()
                    showNextReceipt()
                    showNextConfirmation(confirm)
                } catch {
                    guard !Task.isCancelled else { break }
                    generation = 0
                    try? await Task.sleep(for: .seconds(2))
                }
            }
            await watcher.closeAiAdditionsWatch()
        }
    }

    func stop() {
        watching?.cancel()
        pageRead?.cancel()
        receiptTask?.cancel()
        confirmationTask?.cancel()
    }

    private func readPage(_ offset: UInt64) async -> AiAdditionState? {
        guard let reply = try? await engine.systemAction(.init(action: .aiAdditions(offset: offset), file: nil,
                                                               language: PickerWords.language)),
              case let .aiAdditions(next) = reply else { return nil }
        return next
    }

    private func refreshPage() {
        pageRead?.cancel()
        let requested = offset
        if requested == 0 {
            if state != firstPage { state = firstPage }
            return
        }
        pageRead = Task { [weak self] in
            guard let self, let next = await readPage(requested), !Task.isCancelled, state != next else { return }
            state = next
        }
    }

    private func showNextReceipt() {
        guard receiptTask == nil, let receipt = firstPage?.receipt, receipt.id != received else { return }
        receiptTask = Task { [weak self] in
            guard let self else { return }
            defer {
                receiptTask = nil
                if !Task.isCancelled { showNextReceipt() }
            }
            let delay = ContinuousClock.now.duration(to: nextReceipt)
            if delay > .zero { try? await Task.sleep(for: delay) }
            guard !Task.isCancelled, firstPage?.receipt?.id == receipt.id else { return }
            received = receipt.id
            nextReceipt = ContinuousClock.now.advanced(by: .seconds(7))
            NoticeHUD.shared.show(receipt.text, kind: .confirmation, undo: { [weak self] in
                self?.review(.remove(id: receipt.id))
            })
            let request = SystemReferenceChange.reviewAiAddition(decision: .acknowledge(id: receipt.id))
            do { try await engine.changeReference(request) }
            catch {
                try? await Task.sleep(for: .seconds(1))
                if !Task.isCancelled, firstPage?.receipt?.id == receipt.id {
                    try? await engine.changeReference(request)
                }
            }
        }
    }

    private func showNextConfirmation(_ confirm: @escaping (AiAdditionConfirmation) async -> Bool?) {
        guard confirmationTask == nil, let request = firstPage?.confirmation, request.id != answered else { return }
        confirmationTask = Task { [weak self] in
            guard let self else { return }
            defer {
                confirmationTask = nil
                if !Task.isCancelled { showNextConfirmation(confirm) }
            }
            // Retry native presentation when a sheet, delivery or other UI operation defers it.
            while !Task.isCancelled, firstPage?.confirmation?.id == request.id {
                if !busy, await confirmAddition(request, confirm: confirm) { return }
                try? await Task.sleep(for: .seconds(1))
            }
        }
    }

    private func confirmAddition(_ request: AiAdditionConfirmation,
                                 confirm: (AiAdditionConfirmation) async -> Bool?) async -> Bool {
        busy = true
        defer { busy = false }
        guard let add = await confirm(request) else { return false }
        guard !Task.isCancelled, firstPage?.confirmation?.id == request.id else { return true }
        answered = request.id
        let decision: AiAdditionDecision = add ? .add(id: request.id) : .dontAdd(id: request.id)
        let change = SystemReferenceChange.reviewAiAddition(decision: decision)
        await apply(change)
        if problem != nil {
            try? await Task.sleep(for: .seconds(1))
            if !Task.isCancelled, firstPage?.confirmation?.id == request.id { await apply(change) }
        }
        return true
    }

    func page(_ offset: UInt64) {
        self.offset = offset
        refreshPage()
    }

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
