import AppKit

struct PickerSpeech {
    let query: String
    let immediate: [String]
    let count: String?
    let selection: String?
    let delay: Duration

    func text(query currentQuery: String, isKey: Bool) -> String? {
        guard isKey else { return nil }
        let results: [String] = query == currentQuery ? [count, selection].compactMap { $0 } : []
        let parts = immediate + results
        return parts.isEmpty ? nil : parts.joined(separator: "\n")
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
    private var pending: PickerSpeech?

    func update(_ announcement: PickerAnnouncement?, query: String, skipNotice: Bool = false,
                post: @escaping (PickerSpeech) -> Void) {
        guard let announcement else { return }
        let notice = skipNotice ? nil : announcement.notice
        let immediate = announcement.citation + [notice, announcement.hint].compactMap { $0 }
        guard announcement.results != nil || !immediate.isEmpty else { return }

        let waiting = pending?.query == query ? pending : nil
        cancel()
        let speech: PickerSpeech
        if let results = announcement.results {
            let retained = results.keepCount && waiting?.count != nil ? waiting : nil
            speech = PickerSpeech(query: query, immediate: immediate,
                                  count: retained?.count ?? results.count, selection: results.selection,
                                  delay: retained?.delay ?? .milliseconds(results.delayMs))
        } else {
            speech = PickerSpeech(query: query, immediate: immediate, count: waiting?.count,
                                  selection: waiting?.selection, delay: .zero)
        }
        guard !immediate.isEmpty || speech.count != nil || speech.selection != nil else { return }
        if !immediate.isEmpty || speech.delay == .zero {
            post(speech)
            return
        }
        pending = speech
        task = Task { [weak self] in
            try? await Task.sleep(for: speech.delay)
            guard !Task.isCancelled, let self else { return }
            pending = nil
            task = nil
            post(speech)
        }
    }

    func cancel() {
        task?.cancel()
        task = nil
        pending = nil
    }
}
