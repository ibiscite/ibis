import SwiftUI

struct SettingsPaneIcon: View {
    let pane: SettingsPane

    private var symbol: String {
        switch pane {
        case .general: "gearshape"
        case .libraries: "books.vertical"
        case .appearance: "circle.lefthalf.filled"
        }
    }

    var body: some View {
        Image(systemName: symbol)
            .frame(width: 20)
            .accessibilityHidden(true)
    }
}
