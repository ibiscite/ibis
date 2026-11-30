import SwiftUI

struct SettingsPaneHeading: View {
    let pane: SettingsPane

    var body: some View {
        Text(pane.title)
            .font(.title2.bold())
            .accessibilityAddTraits(.isHeader)
    }
}

struct SettingsPaneIcon: View {
    let pane: SettingsPane

    private var symbol: String {
        switch pane {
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

    init(savedPaste: Bool?, pasteGranted: Bool) {
        switch savedPaste {
        case nil: self = .unknown
        case false?: self = .copyOnly
        case true?: self = pasteGranted ? .ready : .accessNeeded
        }
    }
}
