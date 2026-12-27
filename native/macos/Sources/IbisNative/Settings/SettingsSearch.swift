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

/// One row a search found, with the pane that holds it.
struct SettingsMatch: Hashable, Identifiable {
    let row: SettingsRow
    let pane: SettingsPane

    var id: SettingsRowId { row.id }
    var title: String { SettingsDeclaration.text(row.label) }

    init?(_ hit: SettingsHit, capabilities: SettingsCapabilities) {
        pane = hit.page
        guard let row = pane.page.groups.lazy.flatMap(\.rows).first(where: { $0.id == hit.row }),
              capabilities.supports(row) else { return nil }
        self.row = row
    }
}

extension SettingsDeclaration {
    /// Text sizes in the order the Text size row lists them, smallest first.
    static let textSizes: [TextSize] = {
        guard case let .choice(_, options, _) = textSize.control else { return [] }
        return options.compactMap { TextSize(rawValue: $0.id) }
    }()
}
