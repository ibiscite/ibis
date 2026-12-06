import AppKit
import SwiftUI
import UniformTypeIdentifiers

/// The sidebar of panes with search, and the chosen pane beside it.
struct SettingsRoot: View {
    @ObservedObject var model: SettingsModel
    let shortcuts: OpeningShortcuts
    let loginItem: LoginItem
    let libraries: LibrarySources
    let fixLibrary: (PickerFix) -> Void
    @FocusState private var searchFocus: Bool
    @State private var columns = NavigationSplitViewVisibility.all

    var body: some View {
        NavigationSplitView(columnVisibility: $columns) {
            sidebar
                .font(settingsFont)
                .navigationSplitViewColumnWidth(min: 180, ideal: 200, max: 260)
        } detail: {
            VStack(spacing: 0) {
                if let destination = model.destination {
                    SettingsDetailView(destination: destination, model: model, shortcuts: shortcuts,
                                       loginItem: loginItem, libraries: libraries, fixLibrary: fixLibrary)
                } else {
                    SettingsPaneView(pane: model.pane, model: model, shortcuts: shortcuts, loginItem: loginItem,
                                 libraries: libraries, fixLibrary: fixLibrary)
                    .id(model.pane)
                }
                if let undo = model.resetUndo {
                    Divider()
                    HStack {
                        Text(undo.text)
                        Button(undo.label) { model.undoReset() }
                            .keyboardShortcut("z", modifiers: .command)
                        Spacer()
                    }
                    .padding(12)
                    .accessibilityElement(children: .contain)
                }
            }
            .font(settingsFont)
            .toolbar {
                if model.destination != nil || model.pane.parent != nil {
                    ToolbarItem(placement: .navigation) {
                        Button {
                            if model.destination != nil {
                                model.destination = nil
                            } else if let parent = model.pane.parent {
                                model.choose(parent)
                            }
                        } label: {
                            let back = model.destination == nil ? model.pane.parent?.title : model.pane.title
                            Label(back ?? model.pane.title, systemImage: "chevron.backward")
                        }
                        .keyboardShortcut("[", modifiers: .command)
                    }
                }
            }
        }
        .background {
            GeometryReader { geometry in
                Color.clear.onChange(of: geometry.size.width, initial: true) { old, width in
                    if width < 680 { columns = .detailOnly }
                    else if old < 680 { columns = .all }
                }
            }
        }
        .sheet(item: $model.inspector) { inspector in
            SettingsInspectorView(inspector: inspector, model: model)
        }
        .searchable(text: $model.query, placement: .sidebar, prompt: Text(PickerWords.text(.settingsSearch)))
        .searchFocused($searchFocus)
        .onSubmit(of: .search) { model.revealHighlighted() }
        .onChange(of: model.searchFocused) {
            guard model.searchFocused else { return }
            columns = .all
            searchFocus = true
            model.searchFocused = false
        }
        .navigationTitle(model.pane.title)
    }

    private var settingsFont: Font {
        switch model.saved?.preferences.textSize ?? .default {
        case .smaller: .callout
        case .default: .body
        case .larger: .title3
        }
    }

    @ViewBuilder private var sidebar: some View {
        if model.query.allSatisfy(\.isWhitespace) {
            VStack(spacing: 0) {
                List(selection: Binding<SettingsPane?>(get: { model.pane.root }, set: { if let pane = $0 { model.choose(pane) } })) {
                    ForEach(SettingsPane.allCases.filter { $0.parent == nil && $0 != .about }, id: \.self) { pane in
                        Label(pane.title, systemImage: pane.symbol).tag(pane)
                    }
                }
                Divider()
                Button { model.choose(.about) } label: {
                    Label(SettingsPane.about.title, systemImage: SettingsPane.about.symbol)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .buttonStyle(.borderless)
                .padding(12)
                .accessibilityAddTraits(model.pane == .about ? .isSelected : [])
            }
        } else {
            let matches = model.matches
            List(selection: $model.highlighted) {
                if model.searching {
                    ProgressView().controlSize(.small)
                } else if let problem = model.searchProblem {
                    Text(problem).foregroundStyle(NativeInk.quietText)
                } else if matches.isEmpty {
                    Text(PickerWords.text(.settingsNoResults, model.query)).foregroundStyle(NativeInk.quietText)
                }
                ForEach(matches) { match in
                    Button { model.reveal(match) } label: {
                        Label {
                            VStack(alignment: .leading, spacing: 1) {
                                Text(match.title).lineLimit(2)
                                Text(match.pane.title).font(.caption).foregroundStyle(NativeInk.quietText)
                            }
                        } icon: {
                            Image(systemName: match.pane.symbol)
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .tag(match.id)
                    .accessibilityLabel(Text(match.title))
                    .accessibilityValue(Text(match.pane.title))
                }
            }
            // Return or a double click on a result, once Tab has moved focus into the list.
            .contextMenu(forSelectionType: SettingsRowId.self, menu: { _ in }) { _ in model.revealHighlighted() }
            .accessibilityLabel(Text(PickerWords.text(.settingsSearchResults)))
        }
    }
}

/// One pane: a grouped form with a section per declared group.
private struct SettingsPaneView: View {
    let pane: SettingsPane
    @ObservedObject var model: SettingsModel
    @ObservedObject var shortcuts: OpeningShortcuts
    @ObservedObject var loginItem: LoginItem
    @ObservedObject var libraries: LibrarySources
    let fixLibrary: (PickerFix) -> Void
    @State private var flashed: SettingsRowId?
    @State private var confirmingPageReset = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private var pageChanged: Bool {
        let changed = model.saved?.changedRows ?? []
        return pane.page.groups.contains { group in
            group.rows.contains { row in
                if row.binding == .native(key: .loginItem) { return loginItem.status.isOn }
                if row.binding == .native(key: .automaticUpdates) { return model.updates?.automatic == false }
                return changed.contains(row.id)
            }
        }
    }
    @FocusState private var focused: SettingsRowId?

    /// Until the engine answers, only rows macOS itself knows can be shown.
    private func rows(_ group: SettingsGroup) -> [SettingsRow] {
        group.rows.filter {
            // The settings file opens for repair even when Ibis cannot read it.
            model.capabilities.supports($0)
                && (model.saved != nil || [.native(key: .loginItem), .action(key: .openSettingsFile), .aiApps].contains($0.binding))
        }
    }

    /// The row a search led to, once this pane shows it.
    private var revealable: SettingsReveal? {
        guard let target = model.revealed, pane.page.groups.contains(where: { rows($0).contains { $0.id == target.row } })
        else { return nil }
        return target
    }

    var body: some View {
        ScrollViewReader { scroll in
            Form {
                let saved = model.saved
                if let notice = model.notice { Text(notice).foregroundStyle(NativeInk.quietText) }
                if let problem = model.problem {
                    Section {
                        LabeledContent {
                            if saved == nil { Button(PickerWords.text(.tryAgain)) { model.read() } }
                        } label: {
                            Text(problem).foregroundStyle(NativeInk.labelText)
                        }
                    }
                } else if model.busy && saved == nil {
                    ProgressView().controlSize(.small).frame(maxWidth: .infinity)
                }
                ForEach(pane.page.groups, id: \.id) { group in
                    let rows = rows(group)
                    if !rows.isEmpty {
                        Section {
                            ForEach(rows, id: \.id) { row in
                                SettingsRowView(row: row, model: model, shortcuts: shortcuts, loginItem: loginItem,
                                                libraries: libraries, fixLibrary: fixLibrary)
                                    .id(row.id)
                                    .focused($focused, equals: row.id)
                                    .frame(minHeight: 48)
                                    .listRowBackground(row.id == flashed ? Color.accentColor.opacity(0.15) : nil)
                            }
                        } header: {
                            if let title = group.title {
                                Text(SettingsDeclaration.text(title)).foregroundStyle(NativeInk.labelText)
                            }
                        } footer: {
                            if let footer = group.footer {
                                Text(SettingsDeclaration.text(footer)).foregroundStyle(NativeInk.quietText)
                            }
                        }
                    }
                }
                if let saved, pane == .picker {
                    Section { AppearancePreview(preferences: saved.preferences) }
                }
                if pageChanged {
                    Section {
                        Button(SettingsDeclaration.text(pane.page.reset)) { confirmingPageReset = true }
                            .disabled(model.busy || shortcuts.saving)
                    }
                }
            }
            .formStyle(.grouped)
            .alert(SettingsDeclaration.text("settings-reset-page-confirm"), isPresented: $confirmingPageReset) {
                Button(SettingsDeclaration.text("settings-cancel"), role: .cancel) {}
                Button(SettingsDeclaration.text(pane.page.reset), role: .destructive) {
                    model.resetPage(pane, shortcuts: shortcuts, login: loginItem)
                }
            }
            // Waits for the row to exist, so a jump made while Settings still loads lands too.
            .task(id: revealable) {
                guard let target = revealable else { return }
                await Task.yield()
                withAnimation(reduceMotion ? nil : .default) { scroll.scrollTo(target.row, anchor: .center) }
                flashed = target.row
                focused = target.row
                try? await Task.sleep(for: .seconds(2))
                withAnimation(reduceMotion ? nil : .default) { flashed = nil }
                if !Task.isCancelled, model.revealed == target { model.revealed = nil }
            }
        }
    }
}

/// One declared row, drawn by its kind of control. Its values come from the engine,
/// or for a native row from macOS, so a new row of an existing kind needs no Swift.
/// Each row shows its short help line; the longer help is its tooltip. Settings and
/// the Welcome window both draw rows with it.
struct SettingsRowView: View {
    let row: SettingsRow
    @ObservedObject var model: SettingsModel
    @ObservedObject var shortcuts: OpeningShortcuts
    @ObservedObject var loginItem: LoginItem
    @ObservedObject var libraries: LibrarySources
    @ObservedObject var word = WordPane.shared
    let fixLibrary: (PickerFix) -> Void
    var welcomeAction: ((SettingsAction) -> Void)?
    @State private var confirmingReset = false

    private var title: String { SettingsDeclaration.text(row.label) }
    private var helpLine: String { SettingsDeclaration.text(row.helpLine) }
    private var help: String {
        [SettingsDeclaration.text(row.help), row.settingsKey].compactMap { $0 }.joined(separator: "\n")
    }
    private var changed: Bool {
        if row.binding == .native(key: .loginItem) { return loginItem.status.isOn }
        if row.binding == .native(key: .automaticUpdates) { return model.updates?.automatic == false }
        return model.saved?.changedRows.contains(row.id) == true
    }
    private var locked: Bool { model.busy || shortcuts.saving || libraries.isReplacing }
    /// The declaration dims a row until the switch it depends on is on.
    private var dependencyOff: Bool {
        switch row.enabledWhen {
        case nil: false
        case let .on(key): model.saved?.preferences.value(key).isOn != true
        }
    }

    var body: some View {
        content
            .disabled(locked || dependencyOff)
            .help(help)
            .overlay(alignment: .leading) {
                if changed {
                    Circle().fill(Color.accentColor).frame(width: 6, height: 6)
                        .offset(x: -9)
                        .accessibilityLabel(SettingsDeclaration.text(model.pane.page.changedMarker))
                }
            }
            .contextMenu {
                if let key = row.settingsKey {
                    Button(SettingsDeclaration.text("settings-copy-key")) { copy(key) }
                }
            }
            .accessibilityIdentifier("ibis.settings.\(row.id.rawValue)")
    }

    @ViewBuilder private var content: some View {
        if let updates = model.updates, case let .native(key) = row.binding, key == .updates || key == .automaticUpdates {
            SettingsUpdatesRow(row: row, updates: updates, title: title, helpLine: helpLine)
        } else {
            control
        }
    }

    @ViewBuilder private var control: some View {
        switch row.control {
        case .toggle:
            if let isOn {
                Toggle(isOn: isOn) { label }
                    .toggleStyle(.switch)
                    .disabled(row.binding == .native(key: .loginItem) && !loginItem.status.canToggle)
                if row.binding == .native(key: .loginItem) { LoginItemNotice(item: loginItem) }
            }
        case let .choice(_, options, style):
            if let choice {
                let picker = Picker(selection: choice) {
                    ForEach(options, id: \.id) { option in
                        Text(SettingsDeclaration.text(option.label)).tag(option.id)
                    }
                } label: { label }
                switch style {
                case .segmented: picker.pickerStyle(.segmented)
                case .menu: picker.pickerStyle(.menu)
                }
            }
        case .shortcut:
            if case let .pickerKey(command) = row.binding { keyRecorder(command) } else { shortcutRecorder }
        case .library:
            library
        case .editorEndpoint:
            if let endpoint = model.saved?.editorEndpoint {
                Toggle(isOn: Binding(get: { model.saved?.editorEndpoint.on == true }, set: model.setEditorEndpoint)) {
                    label
                }
                .toggleStyle(.switch)
                EditorEndpointDetail(endpoint: endpoint)
            }
        case .aiApps:
            SettingsAiPane(title: title, helpLine: helpLine, model: model.aiApps) { model.destination = .assistant($0) }
        case let .appDeliveries(copyOnly, empty, forget, paste):
            SettingsAppDeliveries(model: model, title: title, helpLine: helpLine, copyOnly: copyOnly,
                                  empty: empty, forget: forget, paste: paste)
        case let .status(states):
            if row.binding == .native(key: .aiPermission) {
                SettingsAiPermissions(model: model.aiApps) { app in
                    model.choose(.ai)
                    model.destination = .assistant(app)
                } open: { model.choose(.ai) }
            } else if let state = statusState(states) {
                status(state).onAppear { if row.binding == .native(key: .wordPane) { word.refresh() } }
            }
        case let .action(button):
            if case let .action(key) = row.binding {
                actionRow(key, button: button)
                .alert(PickerWords.text(.resetConfirm), isPresented: $confirmingReset) {
                    Button(PickerWords.text(.cancel), role: .cancel) {}
                    Button(PickerWords.text(.resetConfirmButton), role: .destructive) { model.resetAll() }
                } message: {
                    Text(PickerWords.text(.resetConfirmLine))
                }
            }
        case .text:
            // No Mac row declares free text yet; it draws once one does.
            EmptyView()
        }
    }

    @ViewBuilder private func actionRow(_ key: SettingsAction, button: String) -> some View {
        if key == .openAboutLinks {
            ForEach(model.saved?.aboutLinks ?? [], id: \.url) { link in
                if let destination = URL(string: link.url) { Link(link.label, destination: destination) }
            }
        } else if key == .editAppFormats {
            SettingsAppFormats(model: model, title: title)
        } else {
            LabeledContent {
                Button(SettingsDeclaration.text(key == .pauseAi && model.saved?.pauseAi == true ? "settings-resume-ai" : button)) {
                    perform(key)
                }
            } label: {
                if key == .copyVersion {
                    if let icon = NSApp.applicationIconImage {
                        Image(nsImage: icon).resizable().scaledToFit().frame(width: 64, height: 64)
                            .accessibilityHidden(true)
                    }
                    Text(title).font(.title2)
                    Text(SettingsDeclaration.text("settings-about-creator"))
                    Text(helpLine)
                    if let version = model.saved?.versionLabel {
                        Text(version).foregroundStyle(NativeInk.quietText).textSelection(.enabled)
                    }
                } else {
                    Text(title).foregroundStyle(NativeInk.labelText)
                    let line = switch row.id {
                    case .updateChannel: model.saved?.buildChannel ?? helpLine
                    case .defaultFormat: model.saved?.defaultFormat ?? helpLine
                    case .citationLocale: model.saved?.citationLocale ?? helpLine
                    case .zoteroProfile: model.saved?.zoteroProfile ?? helpLine
                    case .settingsFile: model.file?.note ?? helpLine
                    default: helpLine
                    }
                    if !line.isEmpty { Text(line).foregroundStyle(NativeInk.quietText) }
                }
            }
        }
    }

    @ViewBuilder private var label: some View {
        Text(title).foregroundStyle(NativeInk.labelText)
        if !helpLine.isEmpty { Text(helpLine).foregroundStyle(NativeInk.quietText) }
    }

    private var isOn: Binding<Bool>? {
        switch row.binding {
        case let .preference(key):
            Binding(get: { model.saved?.preferences.value(key).isOn ?? false },
                    set: { model.change(key, .boolean($0)) })
        case .native(.loginItem):
            Binding(get: { loginItem.status.isOn }, set: loginItem.setEnabled)
        case .native, .action, .pickerKey, .aiApps, .appDeliveries:
            nil
        }
    }

    private var choice: Binding<String>? {
        guard case let .preference(key) = row.binding else { return nil }
        return Binding(get: { model.saved?.preferences.value(key).choice ?? "" },
                       set: { if $0 != model.saved?.preferences.value(key).choice { model.change(key, .string($0)) } })
    }

    private var shortcutRecorder: some View {
        let current = shortcuts.active?.label ?? PickerWords.text(.shortcutNotAssigned)
        let shown = shortcuts.recording ? PickerWords.text(.recordShortcut) : current
        return LabeledContent {
            HStack(spacing: 8) {
                if shortcuts.hasCustomShortcut {
                    Button(PickerWords.text(.restoreShortcut)) { shortcuts.useDefault() }
                }
                Button { shortcuts.beginRecording() } label: {
                    Text(shown).monospaced(!shortcuts.recording && shortcuts.active != nil).frame(minWidth: 96)
                }
                .accessibilityLabel(PickerWords.text(.shortcutCardChange))
                .accessibilityValue(Text(shown))
                if let welcomeAction {
                    Button(PickerWords.text(.open)) { welcomeAction(.openPicker) }
                }
            }
        } label: {
            Text(title).foregroundStyle(NativeInk.labelText)
            if let issue = shortcuts.issue {
                Text(PickerWords.text(issue)).foregroundStyle(NativeInk.quietText)
            } else if !helpLine.isEmpty {
                Text(helpLine).foregroundStyle(NativeInk.quietText)
            }
        }
    }

    /// A picker command's key: press the button and type the new key, or reset it.
    private func keyRecorder(_ command: PickerActionId) -> some View {
        let key = model.saved?.keys.first { $0.command == command }
        let recording = model.recordingKey == command
        let shown = key?.keys.first.flatMap { PickerActionKey($0)?.glyph } ?? PickerWords.text(.shortcutNotAssigned)
        return LabeledContent {
            HStack(spacing: 8) {
                if key?.custom == true {
                    Button(PickerWords.text(.restoreShortcut)) { model.setKey(command, nil) }
                }
                Button { model.recordKey(for: command) } label: {
                    Text(recording ? PickerWords.text(.recordShortcut) : shown)
                        .monospaced(!recording)
                        .frame(minWidth: 96)
                }
                .accessibilityLabel(Text(title))
                .accessibilityValue(Text(recording ? PickerWords.text(.recordShortcut) : shown))
            }
        } label: {
            Text(title).foregroundStyle(NativeInk.labelText)
            if model.askedKey == command, let refusal = model.saved?.keyRefusal {
                Text(refusal).foregroundStyle(NativeInk.quietText)
            } else if !helpLine.isEmpty {
                Text(helpLine).foregroundStyle(NativeInk.quietText)
            }
        }
    }

    private var library: some View {
        LabeledContent {
            if libraries.saved != nil {
                Button(SettingsDeclaration.text("settings-connection-open")) { model.destination = .library }
            } else {
                Button(PickerWords.text(.choose)) { fixLibrary(.chooseLibrary) }
            }
        } label: {
            SettingsLibrarySources(libraries: libraries)
        }
    }

    /// The state macOS reports for a native status row.
    private func statusState(_ states: [SettingsStatusState]) -> SettingsStatusState? {
        let id: String? = switch row.binding {
        case .native(.pasteAccess):
            model.saved?.preferences.paste != true ? "copying" : model.pasteGranted ? "allowed" : "needed"
        case .native(.wordPane): word.state
        case .native(.screenReading): model.screenGranted ? "allowed" : "needed"
        case .native(.onlinePermission): model.saved?.preferences.onlineActions == true ? "allowed" : "needed"
        case .native(.editorPermission):
            model.saved?.editorEndpoint.on != true ? "needed" : model.saved?.editorEndpoint.address == nil ? "unavailable" : "allowed"
        case .native(.aiPermission): "unknown"
        default: nil
        }
        return states.first { $0.id == id }
    }

    @ViewBuilder private func status(_ state: SettingsStatusState) -> some View {
        if model.pane == .permissions, row.binding == .native(key: .pasteAccess) {
            LabeledContent {
                Button(SettingsDeclaration.text("settings-permission-citing")) {
                    model.choose(.citing)
                    model.revealed = SettingsReveal(row: .pasteAccess)
                }
            } label: {
                Text(title)
                Text(SettingsDeclaration.text(state.text)).foregroundStyle(NativeInk.quietText)
            }
        } else {
            SettingsStatusLine(title: title, state: state, perform: perform)
        }
    }

    private func perform(_ action: SettingsAction) {
        switch action {
        case .allowPaste: model.openPasteAccess()
        case .chooseLibrary: fixLibrary(.chooseLibrary)
        case .openSettingsFile: model.openSettingsFile()
        case .resetSettings: confirmingReset = true
        case .checkForUpdates, .installUpdate, .restartToUpdate: model.updates?.perform(action)
        case .openPicker, .showShortcutCard, .tryPractice: welcomeAction?(action)
        case .setEditorEndpoint: model.setEditorEndpoint(model.saved?.editorEndpoint.on != true)
        case .setUpWord: word.setUp()
        case .removeWord: word.remove()
        case .reloadLibrary: fixLibrary(.reloadLibrary)
        case .openPage: if let target = row.target { model.choose(target) }
        case .openIntegrations: model.choose(row.target ?? .ai)
        case .openOnline: model.choose(.online)
        case .openShortcuts: model.choose(.shortcuts)
        case .openCiting: model.choose(.citing)
        case .showScreenAccess:
            if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture") {
                NSWorkspace.shared.open(url)
            }
        case .pauseAi: model.apply(.pauseAi(paused: model.saved?.pauseAi != true))
        case .clearHistory: model.apply(.clearHistory)
        case .resetPickerKeys: model.apply(.resetPickerKeys)
        case .chooseDefaultFormat: model.inspector = .catalogue(.formats)
        case .chooseCitationLocale: model.inspector = .catalogue(.locales)
        case .chooseZoteroProfile: model.inspector = .catalogue(.zoteroProfiles)
        case .managePinnedStyles: model.inspector = .catalogue(.styles)
        case .manageCustomStyles:
            if let path = model.saved?.file.path {
                let folder = URL(fileURLWithPath: path).deletingLastPathComponent().appending(path: "styles")
                try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
                NSWorkspace.shared.open(folder)
            }
        case .editAppFormats, .openAboutLinks: break
        case .copyDiagnostics:
            model.copyDiagnostics(shortcutRegistered: shortcuts.active != nil && shortcuts.registrationIssue == nil)
        case .copyVersion: if let version = model.saved?.versionLabel { copy(version) }
        case .viewLicence: model.inspector = .licences(project: true)
        case .openSourceLicences: model.inspector = .licences(project: false)
        case .importSettings: model.inspector = .importBackup
        case .exportSettings: chooseBackup()
        case .installCli:
            guard let window = NSApp.keyWindow else { return }
            let panel = NSOpenPanel()
            panel.canChooseFiles = false
            panel.canChooseDirectories = true
            panel.beginSheetModal(for: window) { response in
                if response == .OK, let url = panel.url { model.installCLI(in: url) }
            }
        case .setUpLogin: loginItem.setEnabled(true)
        }
    }
    private func copy(_ text: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
    }

    private func chooseBackup() {
        guard let window = NSApp.keyWindow else { return }
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.json]
        panel.beginSheetModal(for: window) { response in
            if response == .OK, let url = panel.url { model.backup(url, importing: false) }
        }
    }

}

/// A status in the engine's words, with its one action while one is due.
private struct SettingsStatusLine: View {
    let title: String
    let state: SettingsStatusState
    var value: String?
    /// Whether a progress bar shows; a nil fraction is indeterminate.
    var progress = false
    var fraction: Double?
    var canAct = true
    let perform: (SettingsAction) -> Void

    var body: some View {
        LabeledContent {
            if progress {
                ProgressView(value: fraction).progressViewStyle(.linear).frame(width: 120)
                    .accessibilityLabel(Text(SettingsDeclaration.text(state.text, value)))
            }
            if let action = state.action {
                Button(SettingsDeclaration.text(action.label)) { perform(action.id) }.disabled(!canAct)
            }
        } label: {
            Text(title).foregroundStyle(NativeInk.labelText)
            Text(SettingsDeclaration.text(state.text, value)).foregroundStyle(NativeInk.quietText)
        }
    }
}

/// The Updates rows follow the updater as it checks, fetches and stages a new version.
private struct SettingsUpdatesRow: View {
    let row: SettingsRow
    @ObservedObject var updates: UpdateStatus
    let title: String
    let helpLine: String

    var body: some View {
        switch row.control {
        case .toggle:
            Toggle(isOn: $updates.automatic) {
                Text(title).foregroundStyle(NativeInk.labelText)
                if !helpLine.isEmpty { Text(helpLine).foregroundStyle(NativeInk.quietText) }
            }
            .toggleStyle(.switch)
        case let .status(states):
            if let state = states.first(where: { $0.id == updates.stateID }) {
                if updates.isReady {
                    // Restart waits for no citation in progress, which the picker decides: look again each second.
                    TimelineView(.periodic(from: .now, by: 1)) { _ in line(state) }
                } else {
                    line(state)
                }
            }
        default:
            EmptyView()
        }
    }

    private func line(_ state: SettingsStatusState) -> some View {
        SettingsStatusLine(title: title, state: state, value: updates.value,
                           progress: updates.stateID == "downloading", fraction: updates.fraction,
                           canAct: state.action.map { updates.canPerform($0.id) } ?? false,
                           perform: updates.perform)
    }
}
