import AppIntents
import IbisPickerAction
import SwiftUI
import WidgetKit

struct IbisControlIntents: AppIntentsPackage {
    static let includedPackages: [any AppIntentsPackage.Type] = [IbisPickerActionPackage.self]
}

@main
struct IbisControls: WidgetBundle {
    var body: some Widget { OpenPickerControl() }
}

struct OpenPickerControl: ControlWidget {
    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: "com.ibiscite.ibis.open-picker") {
            ControlWidgetButton(action: OpenPickerIntent()) {
                Label("Open Ibis", systemImage: "magnifyingglass")
            }
        }
        .displayName("Open Ibis")
        .description("Search your library and cite a reference.")
    }
}
