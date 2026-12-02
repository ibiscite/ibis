import SwiftUI

extension SettingsControl {
    var options: [SettingsOption] {
        switch self {
        case .choice(_, let options, _): options
        case .switch, .shortcutRecorder, .libraryList, .permissionStatus: []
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
        if case .choice(_, _, .segmented) = row.control {
            picker.pickerStyle(.segmented)
        } else {
            picker.pickerStyle(.menu)
        }
    }

    private var picker: some View {
        let selection = row.control.selection(value)
        return Picker(selection: Binding(
            get: { selection },
            set: { if let id = $0, id != selection { change(row.binding, id) } }
        )) {
            if selection == nil {
                Text(verbatim: "").tag(nil as String?).disabled(true)
            }
            ForEach(row.control.options, id: \.id) { option in
                Text(SettingsDeclaration.text(option.label)).tag(option.id)
            }
        } label: {
            Text(SettingsDeclaration.text(row.label)).foregroundStyle(NativeInk.labelText)
        }
        .help(SettingsDeclaration.text(row.help))
    }
}
