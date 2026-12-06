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
                    LabeledContent(app.name) {
                        if app.canPaste {
                            Picker(app.name, selection: Binding(
                                get: { app.choice },
                                set: { model.setAppDelivery(app.app, $0) }
                            )) {
                                Text(SettingsDeclaration.text(paste)).tag(AppPaste.paste)
                                Text(SettingsDeclaration.text(copyOnly)).tag(AppPaste.copyOnly)
                            }
                            .pickerStyle(.menu)
                            .labelsHidden()
                        } else {
                            Text(SettingsDeclaration.text(copyOnly)).foregroundStyle(NativeInk.quietText)
                        }
                        Button(SettingsDeclaration.text(forget)) { model.setAppDelivery(app.app, nil) }
                    }
                }
            }
        }
    }
}
