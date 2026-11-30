import AppKit

struct PickerAnnouncement: Equatable {
    struct Selection: Equatable {
        let row: PickerRow
        let added: Bool
        let note: String?
    }

    let citation: [String]
    let notice: String?
    let count: String?
    let selection: Selection?
    let waitsForSearch: Bool

    /// The engine also clears Undo when it replaces the draft. The replied-to
    /// intent distinguishes a successful Undo from that reset.
    static func between(_ previous: PickerState?, _ next: PickerState, after intent: PickerIntent? = nil) -> Self? {
        let notice = next.notice.flatMap { $0.text != previous?.notice?.text ? $0 : nil }
        let selection = next.highlight != previous?.highlight ? selectedRow(in: next) : nil
        let searchChanged = next.query != previous?.query
        let count = searchChanged || next.countLabel != previous?.countLabel ? next.countLabel : nil
        let citation = citationChanges(from: previous, to: next, after: intent, notice: notice)
        guard !citation.isEmpty || notice != nil || count != nil || selection != nil else { return nil }
        return Self(citation: citation, notice: notice?.text, count: count, selection: selection,
                    waitsForSearch: (searchChanged || count != nil) && citation.isEmpty && notice == nil)
    }

    private static func selectedRow(in state: PickerState) -> Selection? {
        guard let highlight = state.highlight,
              let row = state.sections.lazy.flatMap(\.rows).first(where: { $0.id == highlight }) else { return nil }
        let entry = state.citation.first { $0.row.id == highlight }
        return Selection(row: row, added: entry?.added == true, note: entry?.note)
    }

    private static func citationChanges(from previous: PickerState?, to next: PickerState,
                                        after intent: PickerIntent?, notice: PickerNotice?) -> [String] {
        guard let previous, let intent, intent != .startOver else { return [] }
        let before = previous.citation.filter(\.added)
        let after = next.citation.filter(\.added)
        let beforeIDs = Set(before.map(\.row.id))
        let afterIDs = Set(after.map(\.row.id))
        var messages: [String] = []
        if intent == .undo, previous.canUndo, !next.canUndo {
            messages.append(PickerWords.text(.undo))
        }
        for entry in after where !beforeIDs.contains(entry.row.id) {
            messages.append("\(title(for: entry)), \(PickerWords.text(.cited))")
        }
        // The removal notice already names the removed reference.
        if notice?.kind != .removal {
            for entry in before where !afterIDs.contains(entry.row.id) {
                messages.append(PickerWords.text(.removedToken, title(for: entry)))
            }
        }
        return messages
    }

    private static func title(for entry: PickerEntry) -> String {
        entry.row.title ?? entry.row.firstAuthor ?? PickerWords.text(.untitled)
    }
}

@MainActor
final class PickerAnnouncer {
    private var pending: Task<Void, Never>?

    func update(from previous: PickerState?, to next: PickerState, after intent: PickerIntent?, in store: PickerStore) {
        guard let announcement = PickerAnnouncement.between(previous, next, after: intent) else {
            if previous?.query != next.query || previous?.countLabel != next.countLabel
                || previous?.highlight != next.highlight {
                cancel()
            }
            return
        }
        cancel()
        pending = Task { [weak store] in
            if announcement.waitsForSearch { try? await Task.sleep(for: .milliseconds(500)) }
            guard !Task.isCancelled, let store, store.isKey, let panel = store.panel,
                  !announcement.waitsForSearch || store.query == next.query else { return }
            let selection = announcement.selection.map {
                ResultRow(row: $0.row, highlighted: true, emphasized: true, added: $0.added, note: $0.note,
                          number: nil, density: store.density, grid: PickerGrid(s: store.scale)).spokenLabel
            }
            let text = (announcement.citation + [announcement.notice, announcement.count, selection].compactMap { $0 })
                .joined(separator: "\n")
            NSAccessibility.post(element: panel, notification: .announcementRequested, userInfo: [
                .announcement: text, .priority: NSAccessibilityPriorityLevel.medium.rawValue,
            ])
        }
    }

    func cancel() {
        pending?.cancel()
        pending = nil
    }
}
