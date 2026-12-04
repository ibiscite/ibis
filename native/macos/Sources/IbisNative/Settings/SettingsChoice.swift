import SwiftUI

extension SettingsControl {
    var options: [SettingsOption] {
        switch self {
        case .choice(_, let options, _): options
        case .switch, .shortcutRecorder, .libraryList, .permissionStatus, .editorEndpoint: []
        }
    }

    func selection(_ id: String) -> String? {
        options.first { $0.id == id }?.id
    }
}

struct SettingsChoice: View {
    let row: SettingsRow
    let value: String
    let change: (String) -> Void

    var body: some View {
        switch row.control {
        case .choice(_, _, .segmented):
            picker.pickerStyle(.segmented)
        case .choice(_, _, .menu), .switch, .shortcutRecorder, .libraryList, .permissionStatus, .editorEndpoint:
            picker.pickerStyle(.menu)
        }
    }

    private var picker: some View {
        let selection = row.control.selection(value)
        return Picker(selection: Binding(
            get: { selection },
            set: { if let id = $0, id != selection { change(id) } }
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
