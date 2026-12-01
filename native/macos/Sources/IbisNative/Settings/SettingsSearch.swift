typealias SettingsPane = SettingsPageId

extension SettingsPane {
    static var allCases: [Self] { SettingsDeclaration.pages.map(\.id) }

    var page: SettingsPage {
        switch self {
        case .general: SettingsDeclaration.generalPage
        case .libraries: SettingsDeclaration.librariesPage
        case .appearance: SettingsDeclaration.appearancePage
        }
    }

    var title: String { SettingsDeclaration.text(page.title) }
}

struct SettingsSearchRow: Hashable, Identifiable {
    let row: SettingsRow
    let pane: SettingsPane
    let groupTitle: String?

    var id: SettingsRowId { row.id }
    var title: String { SettingsDeclaration.text(row.label) }

    fileprivate var aliases: String {
        let words = [pane.page.title, row.help] + [groupTitle].compactMap { $0 }
            + row.searchWords + row.control.options.map(\.label)
        return words.map(SettingsDeclaration.text).joined(separator: " ")
    }

    static let indexed = SettingsDeclaration.pages.flatMap { page in
        page.groups.flatMap { group in
            group.rows.map { Self(row: $0, pane: page.id, groupTitle: group.title) }
        }
    }
}

struct SettingsSearch {
    private(set) var query = ""
    private(set) var matches: [SettingsSearchRow] = []
    private(set) var highlighted: SettingsSearchRow?

    var isSearching: Bool { !query.allSatisfy(\.isWhitespace) }

    mutating func update(_ text: String) {
        guard query != text else { return }
        query = text
        let terms = SearchQuery(text)
        matches = terms.isEmpty ? [] : terms.ranked(SettingsSearchRow.indexed, title: \.title, aliases: \.aliases)
        highlighted = matches.first
    }

    mutating func move(_ step: Int) {
        guard let highlighted, let index = matches.firstIndex(of: highlighted) else { return }
        self.highlighted = matches[min(max(index + step, 0), matches.count - 1)]
    }
}
