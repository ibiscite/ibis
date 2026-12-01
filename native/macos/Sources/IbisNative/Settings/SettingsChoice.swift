import SwiftUI

extension SettingsControl {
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

struct SettingsChoice: View {
    let row: SettingsRow
    let value: String
    let change: (SettingsBinding, String) -> Void

    var body: some View {
        let selection = row.control.selection(value)
        Picker(SettingsDeclaration.text(row.label), selection: Binding(
            get: { selection },
            set: { if let id = $0, id != selection { change(row.binding, id) } }
        )) {
            if selection == nil {
                Text(verbatim: "").tag(nil as String?).disabled(true)
            }
            ForEach(row.control.options, id: \.id) { option in
                Text(SettingsDeclaration.text(option.label)).tag(option.id)
            }
        }
        .help(SettingsDeclaration.text(row.help))
    }
}

extension SettingsResult {
    var pickerSearchGlyph: SearchGlyph {
        // The picker draws the current default while Settings shows no selection.
        SearchGlyph(rawValue: searchGlyph) ?? SearchGlyph(rawValue: SettingsDeclaration.searchGlyph.control.defaultId)!
    }
}
