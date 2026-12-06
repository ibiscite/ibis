import AppKit
import SwiftUI
import UniformTypeIdentifiers

enum SettingsDestination {
    case library
    case delivery(String)
    case format(AppId)
    case assistant(String)
}

struct SettingsDetailView: View {
    let destination: SettingsDestination
    @ObservedObject var model: SettingsModel
    @ObservedObject var shortcuts: OpeningShortcuts
    @ObservedObject var loginItem: LoginItem
    @ObservedObject var libraries: LibrarySources
    let fixLibrary: (PickerFix) -> Void

    var body: some View {
        Form {
            if let notice = model.notice { Text(notice) }
            if let problem = model.problem { Text(problem) }
            switch destination {
            case .library:
                if let source = libraries.saved {
                    Section(source.name) {
                        Text(source.status)
                        if let path = source.file {
                            LabeledContent(SettingsDeclaration.text("settings-library-path"), value: path)
                                .textSelection(.enabled)
                        }
                        HStack {
                            if let fix = source.fix, fix.id != .reloadLibrary {
                                Button(fix.label) { fixLibrary(fix.id) }
                            }
                            Button(PickerWords.text(.settingsReplaceLibrary)) { fixLibrary(.chooseLibrary) }
                            Button(PickerWords.text(.pickerReloadLibrary)) { fixLibrary(.reloadLibrary) }
                        }
                        if source.file == nil {
                            row(SettingsDeclaration.zoteroProfile)
                        }
                        if let message = libraries.replacementMessage { Text(message) }
                    }
                }
            case .delivery(let id):
                if let app = model.saved?.appDeliveries.first(where: { $0.app == id }) {
                    Section(app.name) { delivery(app) }
                }
            case .format(let id):
                if let app = model.saved?.appFormats.first(where: { $0.app == id }) {
                    Section(app.name) { remembered(app) }
                }
            case .assistant(let id):
                SettingsAiDetail(id: id, model: model.aiApps, online: model.saved?.preferences.onlineActions == true)
            }
        }
        .formStyle(.grouped)
    }

    private func row(_ row: SettingsRow) -> some View {
        SettingsRowView(row: row, model: model, shortcuts: shortcuts, loginItem: loginItem,
                        libraries: libraries, fixLibrary: fixLibrary)
    }

    private func remembered(_ app: SettingsAppFormat) -> some View {
        LabeledContent {
            Button(SettingsDeclaration.text("settings-choose")) {
                model.inspector = .rememberedFormat(app.app)
            }
            Button(PickerWords.text(.formatForget)) {
                model.apply(.setAppFormat(app: app.app, format: nil))
                model.destination = nil
            }
        } label: {
            Text(SettingsDeclaration.text("settings-app-remembered-format", app.format.label))
        }
    }

    @ViewBuilder private func delivery(_ app: AppDelivery) -> some View {
        deliveryChoice(app)
        Button(SettingsDeclaration.text("settings-app-delivery-forget")) {
            model.setAppDelivery(app.app, nil)
            model.destination = nil
        }
    }

    @ViewBuilder private func deliveryChoice(_ app: AppDelivery) -> some View {
        let paste = SettingsDeclaration.text("picker-native-paste")
        let copy = SettingsDeclaration.text("settings-app-delivery-copy-only")
        if app.canPaste {
            Picker(app.name, selection: Binding(get: { app.choice }, set: { model.setAppDelivery(app.app, $0) })) {
                Text(paste).tag(AppPaste.paste)
                Text(copy).tag(AppPaste.copyOnly)
            }
        } else {
            Text(copy)
        }
    }
}

struct SettingsAppFormats: View {
    @ObservedObject var model: SettingsModel
    let title: String

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title)
            if model.saved?.appFormats.isEmpty == true {
                Text(SettingsDeclaration.text("settings-app-formats-empty")).foregroundStyle(NativeInk.quietText)
            }
            ForEach(model.saved?.appFormats ?? [], id: \.app) { app in
                LabeledContent {
                    Button(SettingsDeclaration.text("settings-connection-open")) { model.destination = .format(app.app) }
                } label: {
                    Text(app.name)
                    Text(SettingsDeclaration.text("settings-app-remembered-format", app.format.label))
                        .foregroundStyle(NativeInk.quietText)
                }
            }
        }
    }
}

enum SettingsInspector: Hashable, Identifiable {
    case catalogue(SettingsCatalogueRequest)
    case rememberedFormat(AppId)
    case licences(project: Bool)
    case importBackup

    var id: Self { self }
}

struct SettingsInspectorView: View {
    let inspector: SettingsInspector
    @ObservedObject var model: SettingsModel
    @Environment(\.dismiss) private var dismiss
    @State private var options: [SettingsCatalogueOption] = []
    @State private var components: [SettingsLicence] = []
    @State private var selection: String?
    @State private var text: String?
    @State private var problem: String?
    @State private var query = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            if let problem { Text(problem).foregroundStyle(NativeInk.quietText) }
            switch inspector {
            case .importBackup:
                Text(SettingsDeclaration.text("settings-import-confirm")).font(.headline)
                Text(SettingsDeclaration.text("settings-import-confirm-line"))
                HStack {
                    Button(SettingsDeclaration.text("settings-cancel")) { dismiss() }
                    Button(SettingsDeclaration.text("settings-import-button")) { importBackup() }
                }
            case let .licences(project):
                if project { licenceText } else { licences }
                closeButton
            case .catalogue, .rememberedFormat:
                TextField(PickerWords.text(.settingsSearch), text: $query)
                catalogue
                closeButton
            }
        }
        .padding(24)
        .frame(width: 580)
        .task { await load() }
        .task(id: selection) {
            guard case .licences(project: false) = inspector, let selection else { return }
            text = nil
            do {
                let result = try await model.engine.settingsLicences(.view(component: selection))
                if !Task.isCancelled { text = result.text }
            } catch where !Task.isCancelled { problem = pickerError(error) }
            catch {}
        }
    }

    private var closeButton: some View {
        Button(SettingsDeclaration.text(SettingsDeclaration.onboarding.done)) { dismiss() }
            .frame(maxWidth: .infinity, alignment: .trailing)
            .keyboardShortcut(.cancelAction)
    }

    private var licenceText: some View {
        ScrollView {
            if let text {
                Text(verbatim: text).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .frame(height: 260)
    }

    private var licences: some View {
        VStack {
            TextField(SettingsDeclaration.text("settings-licences-search"), text: $query)
            List(selection: $selection) {
                ForEach(components.filter { matches([$0.name, $0.version, $0.expression]) }, id: \.id) { item in
                    LabeledContent(item.name, value: "\(item.version) · \(item.expression)").tag(item.id)
                }
            }
            .frame(height: 140)
            licenceText
        }
    }

    private var catalogue: some View {
        List {
            if inspector != .catalogue(.styles) {
                let key = switch inspector {
                case .catalogue(.locales): "settings-citation-style-default"
                case .catalogue(.zoteroProfiles): "settings-zotero-profile-default"
                default: "settings-format-default"
                }
                Button(SettingsDeclaration.text(key)) { choose(nil) }
            }
            ForEach(options.filter { matches([$0.label, $0.id]) }, id: \.id) { option in
                if inspector == .catalogue(.styles) {
                    Toggle(option.label, isOn: Binding(
                        get: { model.saved?.pinnedStyles.contains(where: { $0.id == option.id }) == true },
                        set: { model.apply(.setPinnedStyle(pinned: $0, style: option.id)) }
                    )).disabled(model.busy)
                } else {
                    Button(option.label) { choose(option.id) }
                }
            }
        }
        .frame(height: 340)
    }

    private func matches(_ fields: [String]) -> Bool {
        query.isEmpty || fields.contains { $0.localizedStandardContains(query) }
    }

    private func load() async {
        do {
            switch inspector {
            case .importBackup: break
            case let .catalogue(request): options = try await model.engine.settingsCatalogue(request)
            case .rememberedFormat: options = try await model.engine.settingsCatalogue(.appFormats)
            case .licences(project: true): text = try await model.engine.settingsLicences(.project).text
            case .licences(project: false): components = try await model.engine.settingsLicences(.list).components
            }
        } catch where !Task.isCancelled { problem = pickerError(error) }
        catch {}
    }

    private func choose(_ id: String?) {
        switch inspector {
        case .catalogue(.formats): model.apply(.setDefaultFormat(format: id))
        case .catalogue(.locales): model.apply(.setCitationLocale(locale: id))
        case .catalogue(.zoteroProfiles): model.apply(.setZoteroProfile(profile: id))
        case let .rememberedFormat(app): model.apply(.setAppFormat(app: app, format: id))
        default: return
        }
        dismiss()
    }

    private func importBackup() {
        guard let window = NSApp.keyWindow else { return }
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.json]
        panel.beginSheetModal(for: window) { response in
            if response == .OK, let file = panel.url {
                dismiss()
                model.backup(file, importing: true)
            }
        }
    }
}
