import AppKit

struct PickerAnnouncement: Equatable {
    let query: String
    let citation: [String]
    let notice: String?
    let noticeID: UInt64?
    let count: String?
    let selection: String?
    let delay: Duration

    static func between(_ previous: PickerState?, _ next: PickerState, after intent: PickerIntent? = nil,
                        pending: Self? = nil, announced: Set<UInt64> = []) -> Self? {
        let notice = next.screen.notice.flatMap {
            $0.id != previous?.screen.notice?.id && !announced.contains($0.id) ? $0 : nil
        }
        let commandFeedback: String? = if case .runPalette? = intent, next.palette == nil { next.readsAs } else { nil }
        let spokenNotice = commandFeedback ?? notice?.text
        let citation = citationChanges(from: previous, to: next, after: intent, notice: notice)
        let countChanged = previous?.query != next.query || previous?.countLabel != next.countLabel
        let selectionChanged = previous?.highlight != next.highlight
        // Tab confirms the added reference and clears the search in the same turn.
        let addedWithTab = intent == .add && !citation.isEmpty
        let count = addedWithTab ? nil : (countChanged ? next.countLabel : pending?.count)
        let speaksSelection = !addedWithTab && (selectionChanged || pending?.selection != nil)
        let selection = speaksSelection ? selectedRow(in: next) : nil
        guard !citation.isEmpty || spokenNotice != nil || count != nil || selection != nil else { return nil }
        let delay: Duration
        if !citation.isEmpty || spokenNotice != nil {
            delay = .zero
        } else if countChanged || count != nil {
            delay = .milliseconds(500)
        } else if !selectionChanged, let pending {
            delay = pending.delay
        } else {
            delay = .milliseconds(120)
        }
        return Self(query: next.query, citation: citation, notice: spokenNotice,
                    noticeID: commandFeedback == nil ? notice?.id : nil, count: count,
                    selection: selection, delay: delay)
    }

    func text(query currentQuery: String, isKey: Bool) -> String? {
        guard isKey else { return nil }
        let results = query == currentQuery ? [count, selection] : []
        let parts = citation + ([notice] + results).compactMap { $0 }
        return parts.isEmpty ? nil : parts.joined(separator: "\n")
    }

    private static func selectedRow(in state: PickerState) -> String? {
        guard let highlight = state.highlight,
              let row = state.screen.sections.lazy.flatMap(\.rows).first(where: { $0.id == highlight }) else { return nil }
        return [row.title, row.authors.first ?? row.firstAuthor]
            .compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: ", ")
    }

    private static func citationChanges(from previous: PickerState?, to next: PickerState,
                                        after intent: PickerIntent?, notice: PickerNotice?) -> [String] {
        guard let previous, let intent else { return [] }
        let before = intent == .startOver ? previous.citation : previous.citation.filter(\.added)
        let after = next.citation.filter(\.added)
        let beforeIDs = Set(before.map(\.target))
        let afterIDs = Set(after.map(\.target))
        var messages = after.filter { !beforeIDs.contains($0.target) }.map {
            "\(title(for: $0)), \(PickerWords.text(.cited))"
        }
        // The removal notice already names the removed reference.
        if notice?.kind != .removal {
            messages += before.filter { !afterIDs.contains($0.target) }.map {
                PickerWords.text(.removedToken, title(for: $0))
            }
        }
        // A change in order can keep the same references.
        let replayedEdit = (intent == .undo && previous.canUndo && !next.canUndo)
            || (intent == .redo && previous.canRedo && !next.canRedo)
        if messages.isEmpty, replayedEdit,
           let restored = next.screen.preview?.text, !restored.isEmpty, restored != previous.screen.preview?.text {
            messages.append(restored)
        }
        return messages
    }

    private static func title(for entry: PickerEntry) -> String {
        entry.row.title
    }

    @MainActor
    func post(in store: PickerStore?) {
        guard let store, let panel = store.panel, let text = text(query: store.query, isKey: store.isKey) else { return }
        NSAccessibility.post(element: panel, notification: .announcementRequested, userInfo: [
            .announcement: text, .priority: NSAccessibilityPriorityLevel.medium.rawValue,
        ])
    }
}

@MainActor
final class PickerAnnouncer {
    private var task: Task<Void, Never>?
    private var pending: PickerAnnouncement?
    private var announced: Set<UInt64> = []

    func update(from previous: PickerState?, to next: PickerState, after intent: PickerIntent? = nil,
                isKey: Bool = true, post: @escaping (PickerAnnouncement) -> Void) {
        let announcement = PickerAnnouncement.between(previous, next, after: intent, pending: pending, announced: announced)
        guard announcement != pending else { return }
        cancel()
        guard let announcement else { return }
        if announcement.delay == .zero {
            if isKey, let id = announcement.noticeID { announced.insert(id) }
            post(announcement)
            return
        }
        pending = announcement
        task = Task { [weak self] in
            try? await Task.sleep(for: announcement.delay)
            guard !Task.isCancelled, let self else { return }
            pending = nil
            task = nil
            post(announcement)
        }
    }

    func alreadySpokeNotice(_ id: UInt64) { announced.insert(id) }

    func reset() {
        cancel()
        announced.removeAll()
    }

    func cancel() {
        task?.cancel()
        task = nil
        pending = nil
    }
}
