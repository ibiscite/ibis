import SwiftUI

struct SettingsPaneIcon: View {
    let pane: SettingsPane

    var body: some View {
        Image(systemName: pane.page.symbol)
            .frame(width: 20)
            .accessibilityHidden(true)
    }
}
