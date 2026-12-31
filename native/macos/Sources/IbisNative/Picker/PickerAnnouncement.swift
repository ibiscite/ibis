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
    func post(in store: SceneDriver?) {
        guard let store, let panel = store.window, let text = text(query: panel.field.stringValue, isKey: panel.isKeyWindow) else { return }
        NSAccessibility.post(element: panel, notification: .announcementRequested, userInfo: [
            .announcement: text, .priority: NSAccessibilityPriorityLevel.medium.rawValue,
        ])
    }
}

@MainActor
final class PickerAnnouncer {
    private var task: Task<Void, Never>?
    private var pending: PickerSpeech?

    func update(_ announcement: PickerAnnouncement?, query: String, fieldIsCurrent: Bool = true,
                post: @escaping (PickerSpeech) -> Void) {
        guard let announcement else { return }
        let immediate = announcement.citation + [announcement.notice, announcement.hint].compactMap { $0 }
        guard announcement.results != nil || !immediate.isEmpty else { return }

        let waiting = fieldIsCurrent && pending?.query == query ? pending : nil
        cancel()
        let speech: PickerSpeech
        if fieldIsCurrent, let results = announcement.results {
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
