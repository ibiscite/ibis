import Foundation

typealias SettingsPane = SettingsPageId

extension SettingsDeclaration {
    /// The words for `id` with the value the shell supplies, such as a version or a time.
    static func text(_ id: String, _ value: String?) -> String {
        let words = text(id)
        return value.map { words.replacingOccurrences(of: "{IBIS_VALUE}", with: $0) } ?? words
    }

    /// The words on either side of the value, for a value drawn as more than text.
    static func parts(_ words: String) -> (before: String, after: String) {
        guard let value = words.range(of: "{IBIS_VALUE}") else { return (words, "") }
        // Fluent's isolates belong to the value, not the separate labels.
        let before = words[..<value.lowerBound].trimmingCharacters(in: CharacterSet(charactersIn: "\u{2068}"))
        let after = words[value.upperBound...].trimmingCharacters(in: CharacterSet(charactersIn: "\u{2069}"))
        return (before, after)
    }
}

/// The features of this build. The engine already leaves out rows the Mac does not have.
struct SettingsCapabilities: Equatable {
    /// Builds with an updater show the Updates rows.
    var updates = false

    func supports(_ row: SettingsRow) -> Bool { updates || row.capability != .updates }
}

struct SettingsMatch: Hashable, Identifiable {
    let id: SettingsRowId
    let pane: SettingsPane
    let title: String
    let detail: SettingsDetailTarget?

    init?(_ hit: SettingsHit, capabilities: SettingsCapabilities) {
        guard SettingsDeclaration.rows[hit.row].map(capabilities.supports) != false else { return nil }
        id = hit.row
        pane = hit.page
        title = hit.title
        detail = hit.detail
    }
}

/// One jump to a row; asking again for the same row is a new jump.
struct SettingsReveal: Equatable {
    let row: SettingsRowId
    var fromSearch = false
    let id = UUID()
}

extension SettingsModel {
    func search() {
        searchTask?.cancel()
        matchGroups = []
        acceptWhenReady = false
        highlighted = nil
        searchProblem = nil
        searching = !query.allSatisfy(\.isWhitespace)
        guard searching else { return }
        searchTask = Task { [weak self, engine, query] in
            do {
                let hits = try await engine.searchSettings(query)
                guard let self, !Task.isCancelled else { return }
                // Keep keyboard navigation in the same order as the grouped sidebar.
                let rows = hits.compactMap { SettingsMatch($0, capabilities: self.capabilities) }
                let groups = Dictionary(grouping: rows, by: \.pane)
                var seen = Set<SettingsPane>()
                matchGroups = rows.compactMap { row in
                    guard seen.insert(row.pane).inserted else { return nil }
                    return (row.pane, groups[row.pane] ?? [])
                }
                highlighted = rows.first?.id
                searching = false
                if acceptWhenReady {
                    acceptWhenReady = false
                    revealHighlighted()
                }
            } catch {
                guard let self, !Task.isCancelled else { return }
                searchProblem = pickerError(error)
                searching = false
            }
        }
    }

    /// Up and down arrows in the search field move through the results.
    func moveHighlight(_ step: Int) -> Bool {
        let matches = matches
        guard !matches.isEmpty else { return false }
        let index = matches.firstIndex { $0.id == highlighted } ?? -step
        highlighted = matches[min(max(index + step, 0), matches.count - 1)].id
        return true
    }

    @discardableResult
    func revealHighlighted() -> Bool {
        if searching {
            acceptWhenReady = true
            return true
        }
        let matches = matches
        guard let match = matches.first(where: { $0.id == highlighted }) ?? matches.first else { return false }
        reveal(match)
        return true
    }

    func reveal(_ match: SettingsMatch) {
        highlighted = match.id
        choose(match.pane, detail: match.detail, reveal: match.id)
    }
}
