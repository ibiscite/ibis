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
    private static let name = LocalizedStringResource("intent-open-ibis", defaultValue: "Open Ibis")

    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: "com.ibiscite.ibis.open-picker") {
            ControlWidgetButton(action: OpenPickerIntent()) {
                Label { Text(Self.name) } icon: { Image(systemName: "magnifyingglass") }
            }
        }
        .displayName(Self.name)
        .description(LocalizedStringResource("intent-control-about", defaultValue: "Search your library and cite a reference."))
    }
}
