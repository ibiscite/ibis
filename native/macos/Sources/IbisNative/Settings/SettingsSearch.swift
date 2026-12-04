typealias SettingsPane = SettingsPageId

extension SettingsPane {
    static var allCases: [Self] { SettingsDeclaration.shown.map(\.id) }

    var page: SettingsPage {
        SettingsDeclaration.shown.first { $0.id == self } ?? SettingsDeclaration.shown[0]
    }

    var title: String { SettingsDeclaration.text(page.title) }
}

struct SettingsSearchRow: Hashable, Identifiable {
    let row: SettingsRow
    let pane: SettingsPane
    let groupTitle: String?

    var id: SettingsRowId { row.id }
    var isPickerKey: Bool { if case .pickerKey = row.binding { true } else { false } }
    var title: String { SettingsDeclaration.text(row.label) }

    fileprivate var aliases: String {
        let words = [pane.page.title, row.help] + [groupTitle].compactMap { $0 }
            + row.searchWords + row.control.options.map(\.label)
        return words.map(SettingsDeclaration.text).joined(separator: " ")
    }

    static let indexed = SettingsDeclaration.shown.flatMap { page in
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
        let ranked = terms.isEmpty ? [] : terms.ranked(SettingsSearchRow.indexed, title: \.title, aliases: \.aliases)
        // Picker keys follow every other row, as the engine ranks them.
        matches = ranked.filter { !$0.isPickerKey } + ranked.filter(\.isPickerKey)
        highlighted = matches.first
    }

    mutating func move(_ step: Int) {
        guard let highlighted, let index = matches.firstIndex(of: highlighted) else { return }
        self.highlighted = matches[min(max(index + step, 0), matches.count - 1)]
    }
}

extension SettingsDeclaration {
    /// The declared panes this Mac draws. The Updates rows wait for the visible updater.
    static let shown: [SettingsPage] = pages.compactMap { page in
        let groups = page.groups.compactMap { group in
            let rows = group.rows.filter { ![.native(key: .updates), .native(key: .automaticUpdates)].contains($0.binding) }
            return rows.isEmpty ? nil : SettingsGroup(footer: group.footer, id: group.id, rows: rows, title: group.title)
        }
        return groups.isEmpty ? nil : SettingsPage(groups: groups, id: page.id, symbol: page.symbol, title: page.title)
    }

    /// Text sizes in the order the Text size row lists them, smallest first.
    static let textSizes: [TextSize] = {
        guard case let .choice(_, options, _) = textSize.control else { return [] }
        return options.compactMap { TextSize(rawValue: $0.id) }
    }()
}
