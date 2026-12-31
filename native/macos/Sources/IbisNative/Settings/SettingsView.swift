import AppKit
import SwiftUI

/// The sidebar of panes with search, and the chosen pane beside it.
struct SettingsRoot: View {
    private enum SidebarRow: Hashable {
        case pane(SettingsPane)
        case match(SettingsRowId)
    }

    @ObservedObject var model: SettingsModel
    let shortcuts: OpeningShortcuts
    @ObservedObject var loginItem: LoginItem
    @ObservedObject var libraries: LibrarySources
    let aiAdditions: AiAdditions?
    @FocusState private var searchFocus: Bool
    @State private var columns = NavigationSplitViewVisibility.all
    @State private var narrow = false

    var body: some View {
        let breakpoint = CGFloat(LayoutTokens.settingsSidebarBreakpoint)
        NavigationSplitView(columnVisibility: $columns) {
            ScrollViewReader { reader in
                sidebar
                    .listStyle(.sidebar)
                    .onChange(of: model.highlighted) { _, id in
                        if let id { reader.scrollTo(SidebarRow.match(id)) }
                    }
            }
            .navigationSplitViewColumnWidth(min: 196, ideal: CGFloat(LayoutTokens.settingsMacSidebar),
                                            max: MacLayout.settingsSidebarMax)
        } detail: {
            VStack(spacing: 0) {
                if let screen = model.screen {
                    SettingsBody(screen: screen, model: model, shortcuts: shortcuts, loginItem: loginItem,
                                 libraries: libraries, aiAdditions: aiAdditions)
                        .id(screen.detail)
                        .id(screen.open)
                } else if let problem = model.problem {
                    SettingsRecovery(model: model, loginItem: loginItem, problem: problem, aiAdditions: aiAdditions)
                } else { ProgressView() }
            }
            .safeAreaInset(edge: .bottom) {
                if let undo = model.resetUndo {
                    HStack(spacing: DesignTokens.gapGroup) {
                        Text(undo.text).fixedSize(horizontal: false, vertical: true)
                        Button(undo.label) { model.undoReset() }
                            .keyboardShortcut("z", modifiers: .command)
                            .disabled(model.busy)
                    }
                    .padding(.horizontal, DesignTokens.gapSection)
                    .padding(.vertical, DesignTokens.gapRelated)
                    .glassEffect(.regular, in: .rect(cornerRadius: DesignTokens.radiusCard))
                    .padding(DesignTokens.gapGroup)
                    .accessibilityElement(children: .contain)
                    // The receipt waits while the pointer is on it, as docs/patterns.md asks on every system.
                    .onHover { model.holdUndo($0) }
                }
            }
            .navigationTitle(model.screen?.title ?? PickerWords.text(.settings).trimmingCharacters(in: ["…"]))
            .toolbar {
                if let screen = model.screen, screen.back {
                    ToolbarItem(placement: .navigation) {
                        let back = SettingsDeclaration.text(SettingsDeclaration.onboarding.back)
                        Button { model.turn(.back(screen: screen.number)) } label: {
                            Label(back, systemImage: "chevron.backward")
                        }
                        .labelStyle(.iconOnly)
                        .help(back)
                        .keyboardShortcut("[", modifiers: .command)
                    }
                }
            }
        }
        .dynamicTypeSize((model.saved?.preferences.textSize ?? .default).dynamicTypeSize)
        // The form reflows when text grows. Only resizing the window folds navigation.
        .foldsSidebar($columns, below: breakpoint)
        .onGeometryChange(for: Bool.self) { $0.size.width < breakpoint } action: { narrow = $0 }
        .searchable(text: $model.query, placement: .sidebar, prompt: Text(PickerWords.text(.settingsSearch)))
        .searchFocused($searchFocus)
        .onChange(of: searchFocus) { if !searchFocus { model.acceptWhenReady = false } }
        .onPreferenceChange(AnchorFrames.self) { model.reviewSidebar = $0 }
        .onChange(of: model.revealed) { _, reveal in
            guard reveal?.fromSearch == true else { return }
            searchFocus = false
            if narrow { columns = .detailOnly }
        }
        .onChange(of: model.searchFocused) {
            guard model.searchFocused else { return }
            columns = .all
            searchFocus = true
            model.searchFocused = false
        }
    }

    private var searchingSettings: Bool { !model.query.allSatisfy(\.isWhitespace) }

    private var sidebar: some View {
        let selection = Binding<SidebarRow?> {
            searchingSettings ? model.highlighted.map(SidebarRow.match) : .pane(model.pane)
        } set: { value in
            switch value {
            case .pane(let pane):
                if model.pane != pane || model.screen?.back == true { model.choose(pane) }
            case .match(let id): model.highlighted = id
            case nil: break
            }
        }
        return List(selection: selection) {
            if !searchingSettings {
                ForEach(model.screen?.pages ?? [], id: \.id) { tab in
                    sidebarLabel(tab)
                }
            } else {
                if model.searching {
                    ProgressView().controlSize(.small).selectionDisabled()
                } else if let problem = model.searchProblem {
                    SettingsWarning(message: problem).selectionDisabled()
                    Button(PickerWords.text(.tryAgain)) {
                        model.search()
                        searchFocus = true
                    }.selectionDisabled()
                } else if model.matches.isEmpty {
                    Text(PickerWords.text(.settingsNoResults, model.query)).foregroundStyle(.secondary)
                    Button(SettingsDeclaration.text("settings-clear-query")) { model.query = ""; searchFocus = true }
                }
                // Results group under their pane, as the sidebar groups panes,
                // so a pane's name and icon are said once, not on every row.
                ForEach(model.matchGroups, id: \.root) { group in
                    Section {
                        ForEach(group.matches) { match in matchRow(match) }
                    } header: {
                        if let tab = tab(group.root) {
                            Text(tab.title)
                                .macTextStyle(.subheadline).fontWeight(.semibold)
                                .foregroundStyle(supportingInk)
                                .accessibilityAddTraits(.isHeader)
                        }
                    }
                }
            }
        }
        .contextMenu(forSelectionType: SidebarRow.self, menu: { _ in }) { _ in
            if searchingSettings { model.revealHighlighted() }
            else if narrow { columns = .detailOnly }
        }
        .accessibilityLabel(Text(PickerWords.text(searchingSettings ? .settingsSearchResults : .settings)))
        .accessibilityValue(Text(searchingSettings ? SettingsDeclaration.text("settings-matching", model.query) : ""))
    }

    private func matchRow(_ match: SettingsMatch) -> some View {
        Button { model.reveal(match) } label: {
            Text(match.title)
                .macTextStyle(.body)
                .lineLimit(3)
                .multilineTextAlignment(.leading)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, minHeight: DesignTokens.control, alignment: .leading)
                .contentShape(Rectangle())
                .anchor(.systemSelection, if: ReviewState.requested != nil && model.highlighted == match.id)
        }
        .buttonStyle(.plain)
        .help(match.title)
        .id(SidebarRow.match(match.id))
        .tag(SidebarRow.match(match.id))
        .accessibilityLabel(Text(match.title))
        .accessibilityValue(Text(tab(match.pane)?.title ?? ""))
    }

    private func tab(_ pane: SettingsPane) -> SettingsTab? { model.screen?.pages.first { $0.id == pane } }

    private func sidebarLabel(_ pane: SettingsTab) -> some View {
        HStack(spacing: DesignTokens.gapRelated) {
            Image(systemName: pane.symbol)
                .symbolRenderingMode(.monochrome)
                .font(.system(.callout, weight: .semibold))
                .foregroundStyle(.white)
                .frame(width: MacLayout.iconWidth, height: MacLayout.iconWidth)
                .background(pane.id.badgeColor.gradient, in: .rect(cornerRadius: DesignTokens.gapRelated))
                .accessibilityHidden(true)
                .anchor(.sidebarIcon(pane.id.rawValue), if: ReviewState.requested != nil)
            Text(pane.title)
                .macTextStyle(.body)
                .fixedSize(horizontal: false, vertical: true)
        }
        .frame(maxWidth: .infinity, minHeight: MacLayout.iconWidth + DesignTokens.gapTight, alignment: .leading)
        .contentShape(Rectangle())
        // Arrow keys move the selection without hiding the next destination.
        .simultaneousGesture(TapGesture().onEnded {
            if narrow { columns = .detailOnly }
        })
        .anchor(.systemSelection, if: ReviewState.requested != nil && model.pane == pane.id)
        .tag(SidebarRow.pane(pane.id))
    }

}

// As in System Settings, the colour belongs to a destination. Selection stays in the system accent.
private extension SettingsPane {
    var badgeColor: Color {
        switch self {
        case .general: .gray
        case .picker: .orange
        case .libraries: .indigo
        case .citing: .ibisInk
        case .editors: .blue
        case .sync: .teal
        case .shortcuts: .gray
        case .ai: .purple
        case .about: .blue
        }
    }
}

/// First launch and Settings offer the same ways to repair an unreadable file.
struct SettingsRecovery: View {
    @ObservedObject var model: SettingsModel
    @ObservedObject var loginItem: LoginItem
    let problem: String
    var aiAdditions: AiAdditions?

    var body: some View {
        Form {
            SettingsWarning(message: model.file?.note ?? problem)
            Button(PickerWords.text(.tryAgain), action: model.read)
                .keyboardShortcut(.defaultAction)
                .disabled(model.busy)
            ForEach((model.file?.recovery ?? []).compactMap { SettingsDeclaration.rows[$0] }, id: \.id) { row in
                if case let .action(button) = row.control {
                    if row.binding == .action(key: .openSettingsFile) {
                        Button(SettingsDeclaration.text(button), action: model.openSettingsFile)
                    } else if row.binding == .action(key: .openLanguageSettings) {
                        Button(SettingsDeclaration.text(button), action: model.openLanguageSettings)
                    }
                } else if row.binding == .native(key: .loginItem) {
                    Toggle(SettingsDeclaration.text(row.label), isOn: Binding(
                        get: { loginItem.status.isOn }, set: loginItem.setEnabled))
                        .disabled(!loginItem.status.canToggle)
                    LoginItemNotice(item: loginItem)
                }
            }
            if let aiAdditions { AiAdditionsSettings(additions: aiAdditions) }
        }.formStyle(.grouped)
    }
}

private struct SettingsBody: View {
    let screen: SettingsScreen
    @ObservedObject var model: SettingsModel
    @ObservedObject var shortcuts: OpeningShortcuts
    @ObservedObject var loginItem: LoginItem
    @ObservedObject var libraries: LibrarySources
    let aiAdditions: AiAdditions?
    @FocusState private var focused: String?
    @FocusState private var nativeFocus: SettingsRowId?
    @State private var expanded: Set<Int> = []
    @State private var filter = ""
    @State private var marked: String?
    @State private var confirmingPageReset = false
    @State private var pinSample = true

    var body: some View {
        VStack(spacing: 0) {
            if pinSample, let first = screen.body.first?.rows.first, first.parts.first == .native(slot: .sample) {
                native(.sample, line: first)
                    .padding(.horizontal, DesignTokens.gapPage)
                    .padding(.top, DesignTokens.gapGroup)
            }
            form
        }
        // Keep the sample visible as result details change. Short windows need the full height to scroll.
        .onGeometryChange(for: Bool.self) { $0.size.height >= MacLayout.sheetSize.height } action: { pinSample = $0 }
    }

    private var form: some View {
        ScrollViewReader { reader in
            Form {
                if let notice = model.notice { Text(notice).textSelection(.enabled) }
                if let problem = model.problem {
                    LabeledContent {
                        Button(SettingsDeclaration.text("settings-detail-refresh")) { model.turn(.refresh) }
                    } label: { SettingsWarning(message: problem) }
                }
                if let prompt = screen.search {
                    NativeTextField(text: filter, focusOnAttach: true, placeholder: prompt, command: moveOrChoose) {
                        guard filter != $0 else { return }
                        filter = $0
                        marked = nil
                        model.turn(.filter(query: $0))
                    }
                }
                ForEach(screen.body.indices, id: \.self) { index in
                    section(screen.body[index], index: index)
                }
                if let reset = screen.reset {
                    if reset.changed || (reset.automaticUpdates && model.updates?.automatic == false) {
                        Button { confirmingPageReset = true } label: {
                            Label(reset.label, systemImage: "arrow.counterclockwise")
                        }.disabled(model.busy || shortcuts.saving)
                    }
                }
            }
            .formStyle(.grouped)
            .onChange(of: marked) { _, id in if let id { reader.scrollTo(id) } }
            .task(id: model.revealed) {
                guard let target = model.revealed else { return }
                for (index, section) in screen.body.enumerated() {
                    guard let row = section.rows.first(where: { $0.origin == target.row }) else { continue }
                    expanded.insert(index)
                    await Task.yield()
                    reader.scrollTo(row.id, anchor: .center)
                    await Task.yield()
                    if let id = row.parts.first?.controlID { focused = id }
                    else { nativeFocus = target.row }
                    try? await Task.sleep(for: .seconds(2))
                    if !Task.isCancelled, model.revealed == target { model.revealed = nil }
                    break
                }
            }
        }
        .alert(model.maintenance?.title ?? "", isPresented: Binding(
            get: { model.maintenance != nil },
            set: { if !$0 { model.maintenance = nil } }
        ), presenting: model.maintenance) { result in
            if let confirm = result.confirm {
                Button(result.dismiss, role: .cancel) {}
                Button(confirm, role: result.action == .uninstall ? .destructive : nil) {
                    model.maintain(result.action, apply: result.plan)
                }
            } else if result.applied, result.action == .uninstall, !result.steps.contains(where: { $0.outcome == .failed }) {
                Button(result.dismiss) { finishRemoval() }
            } else {
                Button(result.dismiss, role: .cancel) {}
            }
        } message: { result in
            Text(result.message)
        }
        .alert(SettingsDeclaration.text("settings-reset-page-confirm"), isPresented: $confirmingPageReset) {
            Button(SettingsDeclaration.text("settings-cancel"), role: .cancel) {}
            if let reset = screen.reset {
                Button(reset.label, role: .destructive) { press(reset.id) }
            }
        }
    }

    @ViewBuilder private func section(_ section: SettingsSection, index: Int) -> some View {
        let rows = section.rows.filter { line in
            if pinSample, index == 0, line.parts.first == .native(slot: .sample) { return false }
            guard let origin = line.origin, let row = SettingsDeclaration.rows[origin] else { return true }
            return model.capabilities.supports(row)
        }
        let heading = section.collapsed ? nil : rows.firstIndex(where: \.isSettingsHeading)
        if let heading, heading > 0 {
            Section { lines(Array(rows[..<heading])) } header: { sectionHeader(section, rows: rows) }
        }
        if !rows.isEmpty {
            Section {
                if section.collapsed {
                    DisclosureGroup(isExpanded: Binding(get: { expanded.contains(index) }, set: {
                        if $0 { expanded.insert(index) } else { expanded.remove(index) }
                    })) { lines(rows) } label: {
                        Text(section.title ?? SettingsDeclaration.text("settings-more")).macTextStyle(.headline)
                    }
                } else if let heading {
                    lines(Array(rows.dropFirst(heading + 1)))
                } else { lines(rows) }
            } header: {
                if let heading {
                    // Keep the engine's row identity so Search can still reveal the group.
                    lines([rows[heading]])
                } else if !section.collapsed { sectionHeader(section, rows: rows) }
            } footer: {
                if let footer = section.footer { Text(footer).macTextStyle(.caption).foregroundStyle(supportingInk) }
            }
        }
    }

    @ViewBuilder private func sectionHeader(_ section: SettingsSection, rows: [SettingsLine]) -> some View {
        if let title = section.title, title != rows.first(where: { !$0.label.isEmpty })?.label || section.caption != nil {
            VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                Text(title).macTextStyle(.headline).accessibilityAddTraits(.isHeader)
                if let caption = section.caption { Text(caption).macTextStyle(.subheadline).foregroundStyle(supportingInk) }
            }
            .fixedSize(horizontal: false, vertical: true)
        }
    }

    private func lines(_ rows: [SettingsLine]) -> some View {
        ForEach(rows, id: \.id) { row in
            let landing = row.origin != nil && model.revealed?.row == row.origin
            Group {
                if case let .native(slot) = row.parts.first {
                    native(slot, line: row)
                } else {
                    SettingsControls(line: row, number: screen.number, model: model, focus: $focused)
                }
            }
            .padding(.leading, row.indented ? DesignTokens.gapSection : 0)
            .disabled(row.disabled || libraries.isReplacing || shortcuts.saving)
            .help([row.help ?? row.description, row.key].compactMap { $0 }.joined(separator: "\n"))
            .contextMenu {
                if let key = row.key {
                    Button(SettingsDeclaration.text("settings-copy-key")) { _ = Diagnostics.copy(key) }
                }
            }
            .accessibilityIdentifier("ibis.settings.\(row.origin?.rawValue ?? row.id)")
            .listRowBackground(landing || marked == row.id ? Color.accentColor.opacity(MacLayout.flashOpacity) : nil)
            .anchor(.measure("settings-search-reveal"), if: ReviewState.requested == .settingsSearch && landing)
            .id(row.id)
        }
    }

    @ViewBuilder private func native(_ slot: SettingsSlot, line: SettingsLine) -> some View {
        switch slot {
        case .sample:
            if let saved = model.saved {
                AppearancePreview(preferences: saved.preferences, row: saved.appearanceSample)
                    .anchor(.measure("appearance-preview"), if: ReviewState.requested != nil)
            }
        case .brand:
            VStack {
                AboutBird(label: line.label, facts: line.facts)
                SettingsDemoButton().buttonStyle(.link)
            }.frame(maxWidth: .infinity)
        case .additions:
            if let aiAdditions { AiAdditionsSettings(additions: aiAdditions) }
        case .palette: EmptyView()
        case .shortcut, .library, .login, .integration, .system:
            if let origin = line.origin, let row = SettingsDeclaration.rows[origin] {
                SettingsRowView(row: row, model: model, shortcuts: shortcuts, loginItem: loginItem,
                                libraries: libraries, focus: $nativeFocus, line: line)
            }
        }
    }

    private func press(_ id: String) { model.turn(.press(id: id, screen: screen.number)) }

    private func moveOrChoose(_ command: Selector) -> Bool {
        let rows = screen.body.flatMap(\.rows).filter { $0.selected != nil && !$0.disabled }
        guard !rows.isEmpty else { return false }
        let at = rows.firstIndex { $0.id == marked }
        switch command {
        case #selector(NSResponder.moveDown(_:)): marked = rows[min((at ?? -1) + 1, rows.count - 1)].id
        case #selector(NSResponder.moveUp(_:)): marked = rows[max((at ?? 1) - 1, 0)].id
        case #selector(NSResponder.insertNewline(_:)):
            guard !model.busy, let row = at.map({ rows[$0] }) ?? (filter.isEmpty ? nil : rows.first),
                  let id = row.parts.first?.controlID else { return false }
            press(id)
            return true
        default: return false
        }
        if let row = rows.first(where: { $0.id == marked }) { NoticeHUD.announce(row.label) }
        return true
    }

    /// After Remove: Ibis stops opening at login, shows itself in Finder for the
    /// Bin, and quits, as Mac apps are removed.
    private func finishRemoval() {
        loginItem.setEnabled(false)
        NSWorkspace.shared.activateFileViewerSelecting([Bundle.main.bundleURL])
        NSApp.terminate(nil)
    }
}

private extension SettingsPart {
    var controlID: String? {
        switch self {
        case let .button(id, _, _), let .switch(_, id, _), let .choice(id, _, _, _), let .field(id, _, _, _, _): id
        case .native: nil
        }
    }
}

private extension SettingsLine {
    var isSettingsHeading: Bool { parts.isEmpty && (origin == .aiApps || origin == .onlineServices) }
}

private struct SettingsControls: View {
    let line: SettingsLine
    let number: UInt64
    @ObservedObject var model: SettingsModel
    let focus: FocusState<String?>.Binding

    private func press(_ id: String) { model.turn(.press(id: id, screen: number)) }

    // The overview lists connection states beside app names. Keep longer explanations below.
    private var appStatus: Bool {
        model.pane == .ai && model.screen?.detail == nil && line.link && line.origin == nil
            && line.trailing.isEmpty && !line.description.isEmpty && !line.description.contains("\n")
    }

    private func revealFocus(_ id: String, activate: (() -> Void)? = nil) -> SettingsControlFocus<String> {
        SettingsControlFocus(focus: focus, id: id, revealing: line.origin != nil && line.origin == model.revealed?.row,
                             activate: activate)
    }

    var body: some View {
        if line.link, case let .button(id, title, _) = line.parts.first {
            let link = Button { press(id) } label: {
                HStack {
                    if let selected = line.selected {
                        Image(systemName: "checkmark").foregroundStyle(.tint)
                            .opacity(selected ? 1 : 0).accessibilityHidden(true)
                    }
                    label
                    Spacer()
                    if appStatus || !line.trailing.isEmpty {
                        Text(appStatus ? line.description : line.trailing)
                            .macTextStyle(.callout).foregroundStyle(supportingInk)
                            .multilineTextAlignment(.trailing)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    if line.selected == nil {
                        Image(systemName: "chevron.forward").foregroundStyle(.secondary).accessibilityHidden(true)
                    }
                }.contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(line.selected == nil ? line.label : "\(title) · \(line.label)")
            .accessibilityValue(line.selected == nil && !line.trailing.isEmpty ? line.trailing : line.description)
            .accessibilityAddTraits(line.selected == true ? .isSelected : [])
            .modifier(revealFocus(id) { press(id) })
            .disabled(model.busy)
            if line.parts.count == 1 { link }
            else {
                LabeledContent { controls(Array(line.parts.dropFirst())) } label: { link }
                    .accessibilityAction(named: Text(line.label)) { press(id) }
            }
        } else if line.isSettingsHeading {
            label.accessibilityElement(children: .combine).accessibilityAddTraits(.isHeader)
        } else if line.parts.isEmpty { label }
        else {
            LabeledContent { controls(line.parts) } label: { label }
        }
    }

    private var label: some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
            Text(line.label).macTextStyle(line.isSettingsHeading ? .headline : .body)
            if !line.description.isEmpty && !appStatus {
                Text(verbatim: line.description).macTextStyle(.subheadline).foregroundStyle(supportingInk)
                    .textSelection(.enabled)
            }
            if let time = line.timestamp {
                Text(Date(timeIntervalSince1970: TimeInterval(time)), format: .dateTime.locale(PickerWords.locale))
                    .macTextStyle(.caption).foregroundStyle(supportingInk)
            }
        }.multilineTextAlignment(.leading).fixedSize(horizontal: false, vertical: true)
    }

    private func controls(_ parts: [SettingsPart]) -> some View {
        HStack(spacing: DesignTokens.gapRelated) {
            if case let .button(id, title, _) = line.reset {
                SettingsResetButton(name: title) { press(id) }.disabled(model.busy)
            }
            ForEach(parts, id: \.controlID) { part in
                switch part {
                case let .button(id, title, main):
                    let button = Button(title, role: line.destructive ? .destructive : nil) { press(id) }
                        .modifier(revealFocus(id) { press(id) }).disabled(model.busy)
                    if main { button.buttonStyle(.borderedProminent) } else { button }
                case let .switch(enabled, id, on):
                    BareSwitch(line.label, isOn: Binding(get: { on }, set: { model.turn(.set(id: id, on: $0)) }))
                        .modifier(revealFocus(id) { model.turn(.set(id: id, on: !on)) })
                        .disabled(!enabled || model.busy)
                case let .choice(id, options, segmented, selected):
                    let selection = Binding(get: { selected }, set: { model.turn(.choose(id: id, option: $0)) })
                    let picker = Picker(line.label, selection: selection) {
                        ForEach(options, id: \.id) { Text($0.label).tag($0.id) }
                    }.labelsHidden()
                    Group {
                        if line.origin == .appearance {
                            ViewThatFits(in: .horizontal) {
                                AppearanceChoices(options: options, selection: selection).fixedSize()
                                picker.pickerStyle(.menu)
                            }
                        } else { picker.settingsChoiceStyle(segmented ? .segmented : .menu) }
                    }
                    .modifier(revealFocus(id)).disabled(model.busy)
                case let .field(id, placeholder, submit, typed, value):
                    SettingsField(model: model, id: id, label: line.label, placeholder: placeholder,
                                  submit: submit, secure: typed == .secret, value: value, focus: focus)
                case .native: EmptyView()
                }
            }
        }
        // With the reset arrow beside it, the row would read a control as plain text.
        .accessibilityElement(children: .contain)
    }
}

/// A refresh can change the saved value while AppKit owns the insertion point
/// or has marked text. Leave that editor alone, even if its string looks clean.
struct SettingsFieldEdit {
    var text = ""
    var dirty = false

    mutating func refresh(_ value: String, focused: Bool) {
        if !focused && !dirty && text != value { text = value }
    }
}

private struct SettingsField: View {
    @ObservedObject var model: SettingsModel
    let id: String
    let label: String
    let placeholder: String
    let submit: String?
    let secure: Bool
    let value: String
    let focus: FocusState<String?>.Binding
    @State private var edit = SettingsFieldEdit()
    @State private var password = ""
    private var text: String { secure ? password : edit.text }
    @State private var submitting = false

    var body: some View {
        Group {
            if secure {
                SecureField("", text: $password, prompt: Text(verbatim: placeholder)).labelsHidden()
                    .onReceive(NotificationCenter.default.publisher(for: NSWindow.willCloseNotification,
                                                                     object: model.hostWindow)) { _ in password = "" }
            } else {
                TextField("", text: Binding(get: { text }, set: { next in
                    edit.text = next
                    if submit == nil {
                        model.editField(id, text: next, saved: value)
                        edit.dirty = model.drafts[id] != nil
                    } else { edit.dirty = next != value }
                }), prompt: Text(verbatim: placeholder)).labelsHidden()
            }
        }
        .accessibilityLabel(label).textFieldStyle(.roundedBorder)
        .frame(idealWidth: MacLayout.settingsFieldWidth, maxWidth: MacLayout.settingsFieldWidth)
        .focused(focus, equals: id)
        .onAppear {
            guard !secure else { return }
            if submit == nil, let draft = model.drafts[id] {
                edit = SettingsFieldEdit(text: draft, dirty: true)
            } else { edit.refresh(value, focused: false) }
        }
        .onChange(of: value) { _, new in
            if !secure { edit.refresh(new, focused: focus.wrappedValue == id) }
        }
        .onChange(of: model.drafts[id]) { _, draft in
            guard !secure, submit == nil, draft == nil else { return }
            edit.dirty = false
            edit.refresh(value, focused: focus.wrappedValue == id)
        }
        .onSubmit(save)
        .onChange(of: focus.wrappedValue) { old, next in
            guard old == id, next != id else { return }
            if !secure && !edit.dirty { edit.refresh(value, focused: false) }
            else if submit == nil, model.draftErrors[id] == nil { save() }
        }
        .onDisappear { if secure { password = "" } }
        .disabled(submitting && submit != nil)
        if let submit {
            Button(submit, action: save).disabled(submitting || !changed)
        } else if !secure, let failure = model.draftErrors[id], !model.busy {
            Button(PickerWords.text(.tryAgain), systemImage: "exclamationmark.circle", action: save)
                .help(failure).accessibilityHint(failure)
            Button(PickerWords.text(.cancel)) {
                model.cancelDraft(id)
                edit = SettingsFieldEdit(text: value)
            }
        }
    }

    private var changed: Bool {
        if !secure && !edit.dirty { return false }
        if submit == nil { return secure ? text != value : model.drafts[id] != nil }
        return !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && text != value
    }

    private func save() {
        guard changed, !submitting else { return }
        if !secure, submit == nil {
            model.submitDraft(id)
            return
        }
        submitting = true
        // Read the password from this field only once the engine asks for Change/Enter.
        let take: (() -> String?)? = secure ? {
            defer { password = "" }
            return text.isEmpty ? nil : text
        } : nil
        model.turn(.enter(id: id, text: secure ? "" : text), secret: take) { success in
            submitting = false
            if secure { password = "" }
            else if success { edit = SettingsFieldEdit(text: value.isEmpty ? "" : text) }
        }
    }
}

/// Makes the revealed control keyboard-reachable with the system's default
/// keyboard navigation settings. Once focus moves on, the control's usual tab behavior resumes.
private struct SettingsControlFocus<ID: Hashable>: ViewModifier {
    let focus: FocusState<ID?>.Binding
    let id: ID
    let revealing: Bool
    let activate: (() -> Void)?
    @Environment(\.isEnabled) private var enabled

    func body(content: Content) -> some View {
        if revealing || focus.wrappedValue == id {
            content
                .focusable()
                .focused(focus, equals: id)
                .onKeyPress(keys: [.space, .return], phases: .down) { press in
                    guard enabled, let activate,
                          press.modifiers.intersection([.command, .option, .control, .shift]).isEmpty else { return .ignored }
                    activate()
                    return .handled
                }
        } else {
            content
        }
    }
}

/// Native slots and the three controls shared with Welcome.
struct SettingsRowView: View {
    let row: SettingsRow
    @ObservedObject var model: SettingsModel
    @ObservedObject var shortcuts: OpeningShortcuts
    @ObservedObject var loginItem: LoginItem
    @ObservedObject var libraries: LibrarySources
    let focus: FocusState<SettingsRowId?>.Binding
    /// Only Welcome supplies this value. Replay shows the saved choices.
    var welcomeFirstRun: Bool?
    private var offersReset: Bool { welcomeFirstRun == nil }
    var line: SettingsLine?

    private var title: String { line?.label ?? SettingsDeclaration.text(row.label) }
    private var helpLine: String {
        if let firstRun = welcomeFirstRun {
            if row.binding == .preference(key: .paste) {
                return Self.pasteHelp(row, firstRun: firstRun, asked: PermissionHelper.shared.asked,
                                      enabled: model.saved?.preferences.paste == true,
                                      granted: model.pasteGranted, limited: model.pasteLimited)
            }
            return SettingsDeclaration.text(row.helpLine)
        }
        return line?.description ?? ""
    }
    private var locked: Bool { model.busy || shortcuts.saving || libraries.isReplacing }
    private func revealFocus(activate: (() -> Void)? = nil) -> SettingsControlFocus<SettingsRowId> {
        SettingsControlFocus(focus: focus, id: row.id, revealing: model.revealed?.row == row.id, activate: activate)
    }

    var body: some View {
        content.disabled(locked).help(SettingsDeclaration.text(row.help))
    }

    @ViewBuilder private var content: some View {
        if let updates = model.updates, case let .native(key) = row.binding,
           key == .updates || key == .automaticUpdates || key == .updateChannel {
            SettingsUpdatesRow(row: row, updates: updates, refresh: { model.turn(.refresh) }, title: title, helpLine: helpLine,
                               focus: focus, revealing: model.revealed?.row == row.id)
        } else {
            control
        }
    }

    @ViewBuilder private var control: some View {
        switch row.control {
        case .toggle:
            if let isOn {
                let canToggle = row.binding != .native(key: .loginItem) || loginItem.status.canToggle
                LabeledContent {
                    HStack(spacing: DesignTokens.gapRelated) {
                        if offersReset, loginItem.canResetToDefault { SettingsResetButton { loginItem.resetToDefault() } }
                        BareSwitch(isOn: isOn) { label }.disabled(!canToggle)
                            .modifier(revealFocus(activate: canToggle ? { isOn.wrappedValue.toggle() } : nil))
                    }
                    .accessibilityElement(children: .contain)
                } label: { label }
                if row.binding == .native(key: .loginItem) { LoginItemNotice(item: loginItem) }
            }
        case .shortcut:
            if case .command = row.binding { keyRecorder } else { shortcutRecorder }
        case let .library(choose):
            library(choose: choose)
        case let .integration(app):
            IntegrationRow(row: row, pane: IntegrationPane.forApp(app))
                .focused(focus, equals: row.id)
        case let .status(states):
            if let state = statusState(states) { status(state) }
        default: EmptyView()
        }
    }

    private var label: some View { label(helpLine) }

    @ViewBuilder private func label(_ line: String) -> some View {
        Text(title).macTextStyle(.body)
        if !line.isEmpty {
            Text(line).macTextStyle(.subheadline)
                .lineLimit(offersReset || row.capability == .nativePaste ? nil : 2)
                .fixedSize(horizontal: false, vertical: true)
                .foregroundStyle(supportingInk)
        }
    }

    private var isOn: Binding<Bool>? {
        switch row.binding {
        case let .preference(key):
            Binding(get: { model.saved?.preferences.value(key).isOn ?? false },
                    set: { model.change(key, .boolean($0)) })
        case .native(.loginItem):
            Binding(get: { loginItem.status.isOn }, set: loginItem.setEnabled)
        case .native, .action, .command, .control, .detailLink:
            nil
        }
    }

    private var shortcutRecorder: some View {
        let restore: (() -> Void)? = shortcuts.hasCustomShortcut ? { shortcuts.useDefault() } : nil
        let note: String? = shortcuts.issue.map { PickerWords.text($0) }
        return recorderRow(restore: restore, note: note) {
            OpeningShortcutButton(shortcuts: shortcuts)
        }
    }

    /// A command's key: press the button and type the new key, or reset it.
    private var keyRecorder: some View {
        let key = model.saved?.keys.first { $0.row == row.id }
        let restore: (() -> Void)? = key?.custom == true ? { model.setKey(row.id, nil) } : nil
        let note: String? = model.askedKey == row.id ? model.saved?.keyRefusal : nil
        return recorderRow(restore: restore, note: note) {
            ShortcutRecorder(key: key?.keys.first.flatMap { PickerActionKey($0)?.glyph },
                             recording: model.recordingKey == row.id, name: title) {
                model.recordKey(for: row.id)
            }
        }
    }

    /// A shortcut row: its title and note, then the reset arrow while the key is custom, and the recorder.
    private func recorderRow(restore: (() -> Void)?, note: String?,
                             @ViewBuilder recorder: () -> some View) -> some View {
        LabeledContent {
            HStack(spacing: DesignTokens.gapRelated) {
                if offersReset, let restore { SettingsResetButton(action: restore) }
                recorder().focused(focus, equals: row.id)
            }
            .accessibilityElement(children: .contain)
        } label: {
            label(note == nil ? helpLine : "")
            if let note {
                SettingsWarning(message: note)
                    .anchor(.measure("settings-shortcut-warning"), if: ReviewState.requested == .settingsShortcutConflict)
            }
        }
    }

    @ViewBuilder private func library(choose: String) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            LabeledContent {
                Button(SettingsDeclaration.text(choose), action: model.chooseLibrary)
                    .focused(focus, equals: row.id)
                    .disabled(model.busy || libraries.isReplacing)
            } label: {
                SavedLibrarySummary(libraries: libraries)
            }
            if let saved = libraries.saved { SpotlightSettings(library: saved) }
        }
        if let problem = libraries.replacementMessage { SettingsWarning(message: problem) }
        FoundLibraryRows(model: model, libraries: libraries)
    }

    private static func pasteState(enabled: Bool, granted: Bool, limited: Bool) -> String {
        if !enabled { "copying" }
        else if granted { "allowed" }
        else if limited { "limited" }
        else { "needed" }
    }

    /// Ready shares the Settings status except when Done can still request access.
    static func pasteHelp(_ row: SettingsRow, firstRun: Bool, asked: Bool,
                          enabled: Bool, granted: Bool, limited: Bool) -> String {
        let id = pasteState(enabled: enabled, granted: granted, limited: limited)
        let mayAsk = firstRun && enabled && !granted && !asked
        if mayAsk && !limited { return SettingsDeclaration.text(row.helpLine) }
        guard case let .status(states) = SettingsDeclaration.rows[.pasteAccess]?.control,
              let state = states.first(where: { $0.id == id }) else { return "" }
        let status = SettingsDeclaration.text(state.text)
        return mayAsk ? status + " " + SettingsDeclaration.text(row.helpLine) : status
    }

    /// The state macOS reports for a native status row.
    private func statusState(_ states: [SettingsStatusState]) -> SettingsStatusState? {
        let id: String? = switch row.binding {
        case .native(.pasteAccess):
            Self.pasteState(enabled: model.saved?.preferences.paste == true,
                            granted: model.pasteGranted, limited: model.pasteLimited)
        case .native(.screenReading): model.screenGranted ? "allowed" : "needed"
        default: nil
        }
        return states.first { $0.id == id }
    }

    @ViewBuilder private func status(_ state: SettingsStatusState) -> some View {
        let systemPermission = row.binding == .native(key: .pasteAccess) || row.binding == .native(key: .screenReading)
        SettingsStatusLine(title: title, state: state, focus: revealFocus(),
                           symbol: systemPermission ? (state.id == "allowed" ? "checkmark.circle" : "lock.circle") : nil,
                           perform: perform)
    }

    private func perform(_ action: SettingsAction) {
        switch action {
        case .allowPaste: model.openPasteAccess()
        case .openShortcuts: model.choose(.shortcuts)
        case .checkForUpdates, .installUpdate, .restartToUpdate: model.updates?.perform(action)
        case .showScreenAccess:
            if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture") {
                NSWorkspace.shared.open(url)
            }
        }
    }

}

/// A warning beside a setting, shown in the same style across panes.
struct SettingsWarning: View {
    let message: String

    var body: some View {
        Label {
            Text(message)
        } icon: {
            Image(systemName: "exclamationmark.triangle")
                .accessibilityHidden(true)
        }
        .macTextStyle(.subheadline)
        .foregroundStyle(supportingInk)
    }
}

/// The light arrow beside a changed setting that puts it back as it came.
struct SettingsResetButton: View {
    var name = SettingsDeclaration.text("settings-reset-row")
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Label(name, systemImage: "arrow.uturn.backward")
                .labelStyle(.iconOnly)
                .frame(width: DesignTokens.target, height: DesignTokens.target)
                .contentShape(Rectangle())
        }
        .buttonStyle(.borderless)
        .foregroundStyle(supportingInk)
        .help(name)
    }
}

/// A status in the engine's words, with its one action while one is due.
private struct SettingsStatusLine: View {
    let title: String
    let state: SettingsStatusState
    let focus: SettingsControlFocus<SettingsRowId>
    var value: String?
    /// Whether a progress bar shows; a nil fraction is indeterminate.
    var progress = false
    var fraction: Double?
    var canAct = true
    var symbol: String?
    let perform: (SettingsAction) -> Void

    var body: some View {
        let text = SettingsDeclaration.text(state.text, value)
        LabeledContent {
            if let symbol, state.action == nil {
                Label(text, systemImage: symbol).macTextStyle(.callout).foregroundStyle(supportingInk)
            }
            if progress {
                ProgressView(value: fraction).progressViewStyle(.linear).frame(width: MacLayout.settingsProgressWidth)
                    .accessibilityLabel(Text(text))
            }
            if let action = state.action {
                let activate = { perform(action.id) }
                Button(SettingsDeclaration.text(action.label), action: activate)
                    .modifier(SettingsControlFocus(focus: focus.focus, id: focus.id, revealing: focus.revealing,
                                                   activate: activate))
                    .disabled(!canAct)
            }
        } label: {
            if state.action == nil {
                Text(title).macTextStyle(.body).modifier(focus)
            } else {
                Text(title).macTextStyle(.body)
            }
            if symbol == nil || state.action != nil {
                Group {
                    if let symbol { Label(text, systemImage: symbol) }
                    else { Text(text) }
                }
                .macTextStyle(.subheadline).foregroundStyle(.primary)
            }
        }
    }
}

/// The Updates rows follow the updater as it checks, fetches and stages a new version.
private struct SettingsUpdatesRow: View {
    let row: SettingsRow
    @ObservedObject var updates: UpdateStatus
    let refresh: () -> Void
    let title: String
    let helpLine: String
    let focus: FocusState<SettingsRowId?>.Binding
    let revealing: Bool

    var body: some View {
        switch row.control {
        case .toggle:
            LabeledContent {
                HStack(spacing: DesignTokens.gapTight) {
                    if !updates.automatic { SettingsResetButton { updates.automatic = true } }
                    BareSwitch(title, isOn: $updates.automatic)
                        .focused(focus, equals: row.id)
                        .onChange(of: updates.automatic) { _, _ in refresh() }
                }
                .accessibilityElement(children: .contain)
                .disabled(updates.updatingPolicy)
            } label: {
                label
            }
        case let .choice(_, options, style):
            LabeledContent {
                let picker = Picker(title, selection: $updates.channel) {
                    ForEach(options, id: \.id) { option in
                        Text(SettingsDeclaration.text(option.label)).tag(option.id)
                    }
                }
                picker.settingsChoiceStyle(style)
                    .labelsHidden()
                    .disabled(updates.updatingPolicy)
                    .focused(focus, equals: row.id)
            } label: {
                label
            }
        case let .status(states):
            if let state = states.first(where: { $0.id == updates.stateID }) {
                if updates.isReady {
                    // Restart waits for no citation in progress, which the picker decides: look again each second.
                    TimelineView(.periodic(from: .now, by: 1)) { _ in line(state) }
                } else {
                    line(state)
                }
                if updates.policyFailed, updates.stateID != "failed",
                   let failure = states.first(where: { $0.id == "failed" }) {
                    Text(SettingsDeclaration.text(failure.text)).macTextStyle(.subheadline)
                }
            }
        default:
            EmptyView()
        }
    }

    @ViewBuilder private var label: some View {
        Text(title).macTextStyle(.body)
        if !helpLine.isEmpty {
            Text(helpLine).macTextStyle(.subheadline).foregroundStyle(supportingInk)
        }
    }

    private func line(_ state: SettingsStatusState) -> some View {
        SettingsStatusLine(title: title, state: state,
                           focus: SettingsControlFocus(focus: focus, id: row.id, revealing: revealing, activate: nil),
                           value: updates.value,
                           progress: updates.stateID == "downloading", fraction: updates.fraction,
                           canAct: state.action.map { updates.canPerform($0.id) } ?? false,
                           perform: updates.perform)
    }
}

extension View {
    /// A long translation can outgrow even a full row of segments.
    @ViewBuilder func settingsChoiceStyle(_ style: SettingsChoiceStyle) -> some View {
        switch style {
        case .segmented:
            ViewThatFits(in: .horizontal) {
                pickerStyle(.segmented)
                    .tint(MacLayout.selection(true).mix(with: .black, by: 0.16))
                    .fixedSize()
                pickerStyle(.menu)
            }
        case .menu:
            pickerStyle(.menu)
        }
    }
}

/// The About bird: a click makes it hop and tells one ibis fact, the next one each time.
private struct AboutBird: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var hops = 0
    @State private var showing = false
    let label: String
    let facts: [String]

    var body: some View {
        Button {
            // Each click hops and tells the next fact, even as the last one closes.
            hops += 1
            showing = true
        } label: {
            MacBrandMark(size: MacLayout.aboutMark)
                .keyframeAnimator(initialValue: Hop(), trigger: hops) { mark, hop in
                    mark.rotationEffect(.degrees(hop.tilt), anchor: .bottom).offset(y: hop.lift)
                } keyframes: { _ in
                    // With Reduce Motion the bird stays put; the fact still shows.
                    let motion: CGFloat = reduceMotion ? 0 : 1
                    KeyframeTrack(\.lift) {
                        SpringKeyframe(-6 * motion, duration: 0.14)
                        SpringKeyframe(0, duration: 0.3, spring: .bouncy)
                    }
                    KeyframeTrack(\.tilt) {
                        CubicKeyframe(-8 * motion, duration: 0.12)
                        CubicKeyframe(4 * motion, duration: 0.14)
                        SpringKeyframe(0, duration: 0.24)
                    }
                }
        }
        .buttonStyle(.plain)
        .pointerStyle(.link)
        .help(label)
        .accessibilityLabel(label)
        .popover(isPresented: $showing, arrowEdge: .trailing) {
            Text(facts[max(hops - 1, 0) % facts.count])
                .fixedSize(horizontal: false, vertical: true)
                .frame(width: MacLayout.popoverWidth)
                .padding(DesignTokens.gapGroup)
        }
    }

    private struct Hop {
        var lift: CGFloat = 0
        var tilt: CGFloat = 0
    }
}
