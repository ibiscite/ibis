import SwiftUI

struct SettingsPage: Sendable {
    let id: String
    let title: PickerWord
    let groups: [SettingsGroup]
}

struct SettingsGroup: Sendable {
    let id: String
    let title: PickerWord?
    let rows: [SettingsRow]
}

struct SettingsRow: Sendable {
    let id: String
    let label: PickerWord
    let help: PickerWord
    let searchWords: [PickerWord]
    let binding: SettingsBinding
    let control: SettingsControl
}

enum SettingsBinding: Sendable {
    case preference(SettingsPreference)
}

enum SettingsControl: Sendable {
    case choice(defaultId: String, options: [SettingsOption])

    var defaultId: String {
        switch self {
        case .choice(let id, _): id
        }
    }

    var options: [SettingsOption] {
        switch self {
        case .choice(_, let options): options
        }
    }

    func selection(_ id: String) -> String? {
        options.first { $0.id == id }?.id
    }
}

struct SettingsOption: Identifiable, Sendable {
    let id: String
    let label: PickerWord
}

struct SettingsChoice: View {
    let row: SettingsRow
    let value: String
    let change: (SettingsBinding, String) -> Void

    var body: some View {
        let selection = row.control.selection(value)
        Picker(PickerWords.text(row.label), selection: Binding(
            get: { selection },
            set: { if let id = $0, id != selection { change(row.binding, id) } }
        )) {
            if selection == nil {
                Text(verbatim: "").tag(nil as String?).disabled(true)
            }
            ForEach(row.control.options) { option in
                Text(PickerWords.text(option.label)).tag(option.id)
            }
        }
        .help(PickerWords.text(row.help))
    }
}

extension SettingsResult {
    var pickerSearchGlyph: SearchGlyph {
        // The picker draws the current default while Settings shows no selection.
        SearchGlyph(rawValue: searchGlyph) ?? SearchGlyph(rawValue: SettingsDeclaration.searchGlyph.control.defaultId)!
    }
}
