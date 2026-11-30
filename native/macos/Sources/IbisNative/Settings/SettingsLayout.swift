import SwiftUI

struct SettingsPaneIcon: View {
    let pane: SettingsPane

    private var symbol: String {
        switch pane {
        case .start: "house"
        case .general: "command"
        case .library: "books.vertical"
        case .appearance: "circle.lefthalf.filled"
        }
    }

    var body: some View {
        Image(systemName: symbol)
            .frame(width: 20)
            .accessibilityHidden(true)
    }
}

enum SettingsPasteReadiness {
    case unknown, copyOnly, accessNeeded, ready

    var wording: PickerWord? {
        switch self {
        case .unknown: nil
        case .copyOnly: .settingsCopyOnly
        case .accessNeeded: .settingsPasteAccessNeeded
        case .ready: .settingsPasteReady
        }
    }

    init(savedPaste: Bool?, pasteGranted: Bool) {
        switch savedPaste {
        case nil: self = .unknown
        case false?: self = .copyOnly
        case true?: self = pasteGranted ? .ready : .accessNeeded
        }
    }
}
