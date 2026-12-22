import Foundation

typealias SettingsPane = SettingsPageId

extension SettingsPane {
    /// The panes in the declaration's order; a pane appears once the engine declares it.
    static var allCases: [Self] { SettingsDeclaration.pages.map(\.id) }

    var parent: Self? { page.parent }

    var root: Self { parent?.root ?? self }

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
             "picker-appearance", "picker-placement", "colour-menu-bar", "screen-reading", "preview-panel",
             "shortcut-card", "settings-file", "word-pane": true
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
