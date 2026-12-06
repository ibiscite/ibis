import Foundation

typealias SettingsPane = SettingsPageId

extension SettingsPane {
    /// The panes in the declaration's order; a pane appears once the engine declares it.
    static var allCases: [Self] { SettingsDeclaration.pages.map(\.id) }

    var page: SettingsPage { SettingsDeclaration.pages.first { $0.id == self }! }

    var title: String { SettingsDeclaration.text(page.title) }

    var symbol: String { page.symbol }
}

extension SettingsDeclaration {
    /// The words for `id` with the value the shell supplies, such as a version or a time.
    static func text(_ id: String, _ value: String?) -> String {
        let words = text(id)
        return value.map { words.replacingOccurrences(of: "{IBIS_VALUE}", with: $0) } ?? words
    }
}

/// The features this Mac has. A capability the app does not know yet stays hidden.
struct SettingsCapabilities: Equatable {
    /// Builds with an updater show the Updates rows.
    var updates = false

    func supports(_ row: SettingsRow) -> Bool {
        switch row.capability.rawValue {
        case "always", "native-paste", "per-app-paste", "paste-permission", "clipboard-restore", "login-item",
             "picker-appearance", "preview-panel", "shortcut-card", "settings-file", "word-pane": true
        case "updates": updates
        default: false
        }
    }
}

/// One row a search found, with the pane that holds it.
struct SettingsMatch: Hashable, Identifiable {
    let row: SettingsRow
    let pane: SettingsPane

    var id: SettingsRowId { row.id }
    var isPickerKey: Bool { if case .pickerKey = row.binding { true } else { false } }
    var title: String { SettingsDeclaration.text(row.label) }

    /// Matches every word of the query against the row's label, help, search words, choices,
    /// group and pane, ignoring case and accents. A label that is the query comes first, then
    /// labels that start with it, then other label matches, then the rest.
    static func search(_ query: String, in capabilities: SettingsCapabilities = SettingsCapabilities()) -> [SettingsMatch] {
        let locale = Locale(identifier: PickerWords.language.rawValue)
        let fold = { (text: String) in text.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: locale) }
        let words = fold(query).split(whereSeparator: \.isWhitespace)
        guard !words.isEmpty else { return [] }
        let phrase = words.joined(separator: " ")
        var titled: [(rank: Int, match: SettingsMatch)] = []
        var described: [SettingsMatch] = []
        for page in SettingsDeclaration.pages {
            for group in page.groups {
                for row in group.rows where capabilities.supports(row) {
                    let match = SettingsMatch(row: row, pane: page.id)
                    let title = fold(match.title)
                    let ids = [page.title, row.helpLine, row.help] + [group.title, group.footer].compactMap { $0 }
                        + row.searchWords + row.control.options.map(\.label)
                    let text = title + " " + fold(ids.map(SettingsDeclaration.text).joined(separator: " "))
                    if words.allSatisfy({ title.contains($0) }) {
                        titled.append((title == phrase ? 0 : title.hasPrefix(phrase) ? 1 : 2, match))
                    }
                    else if words.allSatisfy({ text.contains($0) }) { described.append(match) }
                }
            }
        }
        // A stable sort keeps the panes' order within each rank; picker keys follow every other row,
        // as the engine ranks them.
        let found = titled.enumerated().sorted { ($0.element.rank, $0.offset) < ($1.element.rank, $1.offset) }
            .map(\.element.match) + described
        return found.filter { !$0.isPickerKey } + found.filter(\.isPickerKey)
    }
}

extension SettingsControl {
    var options: [SettingsOption] {
        if case let .choice(_, options, _) = self { options } else { [] }
    }
}

extension SettingsDeclaration {
    /// Text sizes in the order the Text size row lists them, smallest first.
    static let textSizes: [TextSize] = {
        guard case let .choice(_, options, _) = textSize.control else { return [] }
        return options.compactMap { TextSize(rawValue: $0.id) }
    }()
}
