import SwiftUI

struct SettingsAppDeliveries: View {
    @ObservedObject var model: SettingsModel
    let title: String
    let helpLine: String
    let copyOnly: String
    let empty: String
    let forget: String
    let paste: String

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title)
            Text(helpLine).foregroundStyle(NativeInk.quietText)
            if let apps = model.saved?.appDeliveries {
                if apps.isEmpty {
                    Text(SettingsDeclaration.text(empty)).foregroundStyle(NativeInk.quietText)
                }
                ForEach(apps, id: \.app) { app in
                    LabeledContent {
                        Button(SettingsDeclaration.text("settings-connection-open")) { model.destination = .delivery(app.app) }
                        Button(SettingsDeclaration.text(forget)) { model.setAppDelivery(app.app, nil) }
                    } label: {
                        Text(app.name)
                        Text(SettingsDeclaration.text("settings-app-remembered-format",
                                                      SettingsDeclaration.text(app.choice == .paste ? paste : copyOnly)))
                            .foregroundStyle(NativeInk.quietText)
                    }
                }
            }
        }
    }
}
