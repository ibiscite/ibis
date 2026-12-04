import SwiftUI

/// The sidebar of panes with search, and the chosen pane beside it.
struct SettingsRoot: View {
    @ObservedObject var model: SettingsModel
    let shortcuts: OpeningShortcuts
    let loginItem: LoginItem
    let libraries: LibrarySources
    let chooseLibrary: () -> Void
    @FocusState private var searchFocus: Bool

    var body: some View {
        NavigationSplitView {
            sidebar
                .modifier(SettingsScale(larger: model.saved?.preferences.largerText == true))
                .navigationSplitViewColumnWidth(min: 180, ideal: 200, max: 260)
        } detail: {
            SettingsPaneView(pane: model.pane, model: model, shortcuts: shortcuts, loginItem: loginItem,
                             libraries: libraries, chooseLibrary: chooseLibrary)
                .id(model.pane)
                .modifier(SettingsScale(larger: model.saved?.preferences.largerText == true))
        }
        .searchable(text: $model.query, placement: .sidebar, prompt: Text(PickerWords.text(.settingsSearch)))
        .searchFocused($searchFocus)
        .onSubmit(of: .search) { model.revealHighlighted() }
        .onChange(of: model.searchFocused) {
            guard model.searchFocused else { return }
            searchFocus = true
            model.searchFocused = false
        }
        .navigationTitle(model.pane.title)
    }

    @ViewBuilder private var sidebar: some View {
        if model.query.allSatisfy(\.isWhitespace) {
            List(selection: Binding<SettingsPane?>(get: { model.pane }, set: { if let pane = $0 { model.choose(pane) } })) {
                ForEach(SettingsPane.allCases.filter { pane in pane.page.groups.contains { $0.rows.contains(where: \.isSupported) } },
                        id: \.self) { pane in
                    Label(pane.title, systemImage: pane.symbol).tag(pane)
                }
            }
        } else {
            let matches = model.matches
            List(selection: $model.highlighted) {
                if matches.isEmpty {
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

/// Larger Text scales a column's words, controls and spacing together, laid out in the space
/// that stays visible after scaling. The Mac's own text size is separate.
private struct SettingsScale: ViewModifier {
    let larger: Bool

    func body(content: Content) -> some View {
        let scale: CGFloat = larger ? 1.25 : 1
        if scale == 1 {
            content
        } else {
            GeometryReader { viewport in
                content
                    .frame(width: viewport.size.width / scale, height: viewport.size.height / scale)
                    .scaleEffect(scale, anchor: .topLeading)
            }
            .clipped()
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
    let chooseLibrary: () -> Void
    @State private var flashed: SettingsRowId?
    @FocusState private var focused: SettingsRowId?

    /// Until the engine answers, only rows macOS itself knows can be shown.
    private func rows(_ group: SettingsGroup) -> [SettingsRow] {
        group.rows.filter { $0.isSupported && (model.saved != nil || $0.binding == .native(key: .loginItem)) }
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
                if let saved, pane.rawValue == "appearance" {
                    Section {
                        AppearancePreview(appearance: saved.preferences.appearance, density: saved.preferences.density,
                                          searchGlyph: saved.preferences.searchGlyph)
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 8)
                            .accessibilityHidden(true)
                    }
                }
                ForEach(pane.page.groups, id: \.id) { group in
                    let rows = rows(group)
                    if !rows.isEmpty {
                        Section {
                            ForEach(rows, id: \.id) { row in
                                SettingsRowView(row: row, model: model, shortcuts: shortcuts, loginItem: loginItem,
                                                libraries: libraries, chooseLibrary: chooseLibrary)
                                    .id(row.id)
                                    .focused($focused, equals: row.id)
                                    .listRowBackground(row.id == flashed ? Color.accentColor.opacity(0.15) : nil)
                            }
                        } header: {
                            if let title = group.title {
                                Text(SettingsDeclaration.text(title)).foregroundStyle(NativeInk.labelText)
                            }
                        }
                    }
                }
            }
            .formStyle(.grouped)
            // Waits for the row to exist, so a jump made while Settings still loads lands too.
            .task(id: revealable) {
                guard let target = revealable else { return }
                await Task.yield()
                withAnimation { scroll.scrollTo(target.row, anchor: .center) }
                flashed = target.row
                focused = target.row
                try? await Task.sleep(for: .seconds(2))
                withAnimation { flashed = nil }
                if !Task.isCancelled, model.revealed == target { model.revealed = nil }
            }
        }
    }
}

/// One declared row, drawn by its kind of control. Its values come from the engine,
/// or for a native row from macOS, so a new row of an existing kind needs no Swift.
private struct SettingsRowView: View {
    let row: SettingsRow
    @ObservedObject var model: SettingsModel
    @ObservedObject var shortcuts: OpeningShortcuts
    @ObservedObject var loginItem: LoginItem
    @ObservedObject var libraries: LibrarySources
    let chooseLibrary: () -> Void

    private var title: String { SettingsDeclaration.text(row.label) }
    private var help: String { SettingsDeclaration.text(row.help) }
    private var locked: Bool { model.busy || shortcuts.saving || libraries.isReplacing }

    var body: some View {
        content
            .accessibilityIdentifier("ibis.settings.\(row.id.rawValue)")
    }

    @ViewBuilder private var content: some View {
        switch row.control {
        case .switch:
            if let isOn {
                Toggle(isOn: isOn) { label }
                    .toggleStyle(.switch)
                    .disabled(row.binding == .native(key: .loginItem) ? !loginItem.status.canToggle : locked)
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
                case .segmented: picker.pickerStyle(.segmented).disabled(locked)
                case .menu: picker.pickerStyle(.menu).disabled(locked)
                }
            }
        case .shortcutRecorder:
            shortcutRecorder.disabled(locked)
        case .libraryList:
            library.disabled(locked)
        case .permissionStatus:
            permission.disabled(locked)
        }
    }

    @ViewBuilder private var label: some View {
        Text(title).foregroundStyle(NativeInk.labelText)
        if !help.isEmpty { Text(help).foregroundStyle(NativeInk.quietText) }
    }

    private var isOn: Binding<Bool>? {
        switch row.binding {
        case let .preference(key):
            Binding(get: { model.saved?.preferences.value(key).isOn ?? false },
                    set: { model.change(key, .boolean($0)) })
        case .native(.loginItem):
            Binding(get: { loginItem.status.isOn }, set: loginItem.setEnabled)
        case .native, .action:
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
                .accessibilityLabel(Text(title))
                .accessibilityValue(Text(shown))
            }
        } label: {
            Text(title).foregroundStyle(NativeInk.labelText)
            if let issue = shortcuts.issue {
                Text(PickerWords.text(issue)).foregroundStyle(NativeInk.quietText)
            } else if !help.isEmpty {
                Text(help).foregroundStyle(NativeInk.quietText)
            }
        }
    }

    private var library: some View {
        let action: PickerWord = if libraries.missingFile != nil {
            .findSource
        } else if libraries.saved != nil {
            .settingsReplaceLibrary
        } else {
            .choose
        }
        return VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .top, spacing: 12) {
                SettingsLibrarySources(libraries: libraries)
                Button(PickerWords.text(action), action: chooseLibrary).fixedSize()
            }
            if libraries.isReplacing { ProgressView().controlSize(.small) }
        }
        .help(help)
    }

    /// A permission macOS grants: its status trails the label, and while macOS still
    /// needs consent the row offers the way there.
    @ViewBuilder private var permission: some View {
        let paste = model.saved?.preferences.paste == true
        LabeledContent {
            if paste && !model.pasteGranted {
                Button(PickerWords.text(.openSystemSettings)) { model.openPasteAccess() }
            } else if paste {
                status(.settingsPasteReady, symbol: "checkmark.circle.fill", tint: .green)
            }
        } label: {
            Text(title).foregroundStyle(NativeInk.labelText)
            if !paste {
                Text(PickerWords.text(.copyMode)).foregroundStyle(NativeInk.quietText)
            } else if !model.pasteGranted {
                status(.settingsPasteAccessNeeded, symbol: "exclamationmark.triangle.fill", tint: .yellow)
                if !help.isEmpty { Text(help).foregroundStyle(NativeInk.quietText) }
            }
        }
    }

    /// A status with its symbol, so it never rests on colour alone.
    private func status(_ word: PickerWord, symbol: String, tint: Color) -> some View {
        Text("\(Text(Image(systemName: symbol)).foregroundStyle(tint)) \(PickerWords.text(word))")
            .foregroundStyle(NativeInk.quietText)
    }
}
