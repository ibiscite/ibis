enum SettingsPane: String, CaseIterable {
    case general, library, appearance

    var title: String {
        switch self {
        case .general: PickerWords.text(.settingsGeneral)
        case .appearance: SettingsDeclaration.text(SettingsDeclaration.appearancePage.title)
        case .library: PickerWords.text(.library)
        }
    }
}

enum SettingsSearchRow: String, CaseIterable, Identifiable {
    case library, shortcut, paste, loginItem, appearance, searchGlyph, density, largerText

    private static let declared = SettingsDeclaration.pages.flatMap { page in
        page.groups.flatMap { group in
            group.rows.compactMap { row in
                allCases.first { $0.declaredId == row.id }.map {
                    (destination: $0, page: page, group: group, row: row)
                }
            }
        }
    }
    fileprivate static let indexed = allCases.filter { $0.declaredId == nil } + declared.map(\.destination)

    private var declaredId: String? {
        self == .searchGlyph ? SettingsDeclaration.searchGlyph.id : nil
    }

    private var declaredRow: (destination: Self, page: SettingsPage, group: SettingsGroup, row: SettingsRow)? {
        Self.declared.first { $0.destination == self }
    }

    var id: Self { self }

    var pane: SettingsPane {
        if let declaredRow, let pane = SettingsPane(rawValue: declaredRow.page.id) {
            return pane
        }
        return switch self {
        case .shortcut, .paste, .loginItem: .general
        case .library: .library
        case .appearance, .searchGlyph, .density, .largerText: .appearance
        }
    }

    var title: String {
        let word: PickerWord
        switch self {
        case .library: word = .library
        case .shortcut: word = .open
        case .paste: word = .automaticPaste
        case .loginItem: word = .loginItem
        case .appearance: word = .appearance
        case .searchGlyph: return SettingsDeclaration.text(SettingsDeclaration.searchGlyph.label)
        case .density: word = .density
        case .largerText: word = .largerText
        }
        return PickerWords.text(word)
    }

    private var searchWords: [PickerWord] {
        switch self {
        case .library: [.choose, .settingsReplaceLibrary, .findSource, .settingsSessionSource, .actionWordsChoose]
        case .shortcut: [.shortcuts, .settingsShortcutWords, .restoreShortcut]
        case .paste: [.pasteSettings, .settingsPasteWords, .pasteNeedsAccess]
        case .loginItem: [.settingsLoginWords]
        case .appearance: [.settingsAppearanceWords]
        case .searchGlyph: []
        case .density: [.compact, .comfortable]
        case .largerText: [.settingsTextSize, .actionWordsText]
        }
    }

    fileprivate var aliases: String {
        if let (_, page, group, row) = declaredRow {
            let words = [page.title, row.help] + [group.title].compactMap { $0 }
                + row.searchWords + row.control.options.map(\.label)
            return words.map(SettingsDeclaration.text).joined(separator: " ")
        }
        return ([pane.title] + searchWords.map { PickerWords.text($0) }).joined(separator: " ")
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
