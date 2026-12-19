import AppKit
import CIbisNative
import SwiftUI
import UniformTypeIdentifiers

/// The sidebar of panes with search, and the chosen pane beside it.
struct SettingsRoot: View {
    private enum SidebarRow: Hashable {
        case pane(SettingsPane)
        case match(SettingsRowId)
    }

    @ObservedObject var model: SettingsModel
    let shortcuts: OpeningShortcuts
    let loginItem: LoginItem
    let libraries: LibrarySources
    let aiAdditions: AiAdditions?
    let fixLibrary: (PickerFix) -> Void
    @FocusState private var searchFocus: Bool
    @State private var columns = NavigationSplitViewVisibility.all
    @State private var narrow = false
    @State private var detailTitle: String?

    var body: some View {
        let sidebarWidth = CGFloat(LayoutTokens.settingsMacSidebar)
        NavigationSplitView(columnVisibility: $columns) {
            sidebar
                .listStyle(.sidebar)
                .navigationSplitViewColumnWidth(min: sidebarWidth, ideal: sidebarWidth, max: MacLayout.settingsSidebarMax)
        } detail: {
            VStack(spacing: 0) {
                if let target = model.details.last {
                    Form {
                        if let notice = model.notice { Text(notice) }
                        if let problem = model.problem { Text(problem) }
                        if target == .projects {
                            SettingsProjects(model: model)
                                .disabled(model.busy)
                        } else {
                            SettingsDetailContents(
                            target: target, model: model, fixLibrary: fixLibrary,
                            copyDiagnostics: {
                                model.copyDiagnostics(shortcutRegistered: shortcuts.active != nil && shortcuts.registrationIssue == nil)
                            },
                            title: { if model.details.last == target { detailTitle = $0 } }
                        )
                        .disabled(model.busy || libraries.isReplacing)
                            .id(target)
                        }
                    }
                    .formStyle(.grouped)
                    .environment(\.backgroundMaterial, nil)
                } else {
                    SettingsPaneView(pane: model.pane, model: model, shortcuts: shortcuts, loginItem: loginItem,
                                 libraries: libraries, aiAdditions: aiAdditions, fixLibrary: fixLibrary)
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
                    .padding(DesignTokens.gapGroup)
                    .accessibilityElement(children: .contain)
                    // The receipt waits while the pointer is on it, as docs/patterns.md asks on every system.
                    .onHover { model.holdUndo($0) }
                }
            }
            .navigationTitle(model.details.last == .projects ? SettingsDeclaration.text("settings-projects")
                             : detailTitle ?? model.pane.title)
            .onChange(of: model.details.last) { _, _ in detailTitle = nil }
            .toolbar {
                if !model.details.isEmpty || model.pane.parent != nil {
                    ToolbarItem(placement: .navigation) {
                        Button {
                            if !model.details.isEmpty {
                                model.details.removeLast()
                            } else if let parent = model.pane.parent {
                                model.choose(parent)
                            }
                        } label: {
                            let back = model.details.isEmpty ? model.pane.parent?.title : model.pane.title
                            Label(back ?? model.pane.title, systemImage: "chevron.backward")
                        }
                        .keyboardShortcut("[", modifiers: .command)
                    }
                }
            }
        }
        .dynamicTypeSize((model.saved?.preferences.textSize ?? .default).dynamicTypeSize)
        .background {
            GeometryReader { geometry in
                Color.clear.onChange(of: geometry.size.width, initial: true) { old, width in
                    let breakpoint = CGFloat(LayoutTokens.settingsSidebarBreakpoint)
                    narrow = width < breakpoint
                    if narrow { columns = .detailOnly }
                    else if old < breakpoint { columns = .all }
                }
            }
        }
        .searchable(text: $model.query, placement: .sidebar, prompt: Text(PickerWords.text(.settingsSearch)))
        .searchFocused($searchFocus)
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
            case .pane(let pane): if model.pane != pane { model.choose(pane) }
            case .match(let id): model.highlighted = id
            case nil: break
            }
        }
        return List(selection: selection) {
            if !searchingSettings {
                Section {
                    ForEach(SettingsPane.allCases.filter { $0.parent == nil && $0 != .about }, id: \.self) { pane in
                        sidebarLabel(pane)
                        ForEach(SettingsPane.allCases.filter { $0.parent == pane }, id: \.self) { child in
                            sidebarLabel(child)
                        }
                    }
                }
                Section {
                    sidebarLabel(.about)
                }
            } else {
                if model.searching {
                    ProgressView().controlSize(.small)
                } else if let problem = model.searchProblem {
                    Text(problem).foregroundStyle(.secondary)
                } else if model.matches.isEmpty {
                    Text(PickerWords.text(.settingsNoResults, model.query)).foregroundStyle(.secondary)
                }
                // Results group under their pane, as the sidebar groups panes,
                // so a pane's name and icon are said once, not on every row.
                ForEach(matchGroups, id: \.root) { group in
                    Section {
                        ForEach(group.matches) { match in matchRow(match) }
                    } header: {
                        // The pane's name on the rows' edge, as the sidebar heads its groups.
                        Text(group.root.title).foregroundStyle(supportingInk)
                    }
                }
            }
        }
        .contextMenu(forSelectionType: SidebarRow.self, menu: { _ in }) { _ in
            if searchingSettings { model.revealHighlighted() }
        }
        .accessibilityLabel(Text(PickerWords.text(searchingSettings ? .settingsSearchResults : .settings)))
    }

    private var matchGroups: [(root: SettingsPane, matches: [SettingsMatch])] {
        var groups: [(root: SettingsPane, matches: [SettingsMatch])] = []
        for match in model.matches {
            if let index = groups.firstIndex(where: { $0.root == match.pane.root }) {
                groups[index].matches.append(match)
            } else {
                groups.append((match.pane.root, [match]))
            }
        }
        return groups
    }

    private func matchRow(_ match: SettingsMatch) -> some View {
        Button { model.reveal(match) } label: {
            VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                Text(match.title).lineLimit(2)
                // A setting on a page inside the pane names that page.
                if match.pane != match.pane.root {
                    Text(match.pane.title).macTextStyle(.caption).foregroundStyle(supportingInk)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(Rectangle())
            .anchor(.systemSelection, if: ReviewState.requested != nil && model.highlighted == match.id)
        }
        .buttonStyle(.plain)
        .tag(SidebarRow.match(match.id))
        .accessibilityLabel(Text(match.title))
        .accessibilityValue(Text(match.pane.title))
    }

    private func sidebarLabel(_ pane: SettingsPane) -> some View {
        Label {
            Text(pane.title)
        } icon: {
            SettingsSidebarIcon(pane: pane)
                .anchor(.sidebarIcon(pane.rawValue), if: ReviewState.requested != nil)
        }
        .padding(.leading, pane.parent == nil ? 0 : DesignTokens.gapSection)
        .anchor(.systemSelection, if: ReviewState.requested != nil && model.pane == pane)
        .tag(SidebarRow.pane(pane))
    }

}

/// One pane: a grouped form with a section per declared group.
private struct SettingsPaneView: View {
    let pane: SettingsPane
    @ObservedObject var model: SettingsModel
    @ObservedObject var shortcuts: OpeningShortcuts
    @ObservedObject var loginItem: LoginItem
    @ObservedObject var libraries: LibrarySources
    let aiAdditions: AiAdditions?
    let fixLibrary: (PickerFix) -> Void
    @State private var flashed: SettingsReveal?
    @State private var confirmingPageReset = false
    /// Closed groups the person opened, or a search opened, on this page.
    @State private var openGroups: Set<String> = []
    @State private var previewKeys: [PreviewClient.Shortcut] = []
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
            // The settings file opens for repair, and Language & Region for the language, even when Ibis cannot read it.
            model.capabilities.supports($0)
                && (model.saved != nil || [.native(key: .loginItem), .action(key: .openSettingsFile), .action(key: .openLanguageSettings), .aiApps].contains($0.binding))
        }
    }

    /// The row a search led to, once this pane shows it.
    private var revealable: SettingsReveal? {
        guard let target = model.revealed, pane.page.groups.contains(where: { rows($0).contains { $0.id == target.row } })
        else { return nil }
        return target
    }

    var body: some View {
        Form {
            let saved = model.saved
            if let notice = model.notice { Text(notice).foregroundStyle(.secondary) }
            if let problem = model.problem {
                Section {
                    LabeledContent {
                        if saved == nil { Button(PickerWords.text(.tryAgain)) { model.read() } }
                    } label: {
                        Text(problem)
                    }
                }
            } else if model.busy && saved == nil {
                ProgressView().controlSize(.small).frame(maxWidth: .infinity)
            }
            if pane == .ai, let aiAdditions { AiAdditionsSettings(additions: aiAdditions) }
            ForEach(pane.page.groups, id: \.id) { group in
                let rows = rows(group)
                if !rows.isEmpty {
                    Section {
                        if group.collapsed {
                            DisclosureGroup(SettingsDeclaration.text(group.title ?? "settings-more"), isExpanded: Binding(
                                get: { openGroups.contains(group.id) },
                                set: { open in
                                    if open { openGroups.insert(group.id) } else { openGroups.remove(group.id) }
                                })) {
                                settingsRows(rows)
                            }
                        } else {
                            settingsRows(rows)
                        }
                    } header: {
                        // A lone row that names its group says the title itself.
                        if let title = group.title, !group.collapsed,
                           rows.count > 1 || rows.first.map({ SettingsDeclaration.text($0.label) }) != SettingsDeclaration.text(title) {
                            Text(SettingsDeclaration.text(title))
                        }
                    } footer: {
                        if let footer = group.footer {
                            Text(SettingsDeclaration.text(footer)).macTextStyle(.caption).foregroundStyle(supportingInk)
                        }
                    }
                }
                if group.id == "appearance", let saved {
                    Section { AppearancePreview(preferences: saved.preferences) }
                }
                // Obsidian sits under the writing apps, once Obsidian lists a vault.
                if group.id == "writing" { ObsidianSettings(pane: .shared) }
                if group.id == "online" { ZenodoSettings(tokens: ZenodoKeychain()) }
            }
            if pane == .shortcuts, !previewKeys.isEmpty {
                Section(PickerWords.text(.previewShortcuts)) {
                    ForEach(previewKeys, id: \.id) { shortcut in
                        LabeledContent(shortcut.title, value: shortcut.label)
                    }
                }
            }
            if pageChanged {
                Section {
                    Button(SettingsDeclaration.text(pane.page.reset)) { confirmingPageReset = true }
                        .disabled(model.busy || shortcuts.saving)
                }
            }
        }
        .formStyle(.grouped)
        .environment(\.backgroundMaterial, nil)
        // Obsidian's vaults are read only where they show, so no other pane makes macOS ask for a folder.
        .onAppear { if pane == .citing { ObsidianPane.shared.refresh() } }
        .task(id: pane) {
            if pane == .shortcuts {
                previewKeys = (try? await PreviewClient(engine: model.engine).shortcuts()) ?? []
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
            Button(SettingsDeclaration.text(pane.page.reset), role: .destructive) {
                model.resetPage(pane, login: loginItem)
            }
        }
        .onChange(of: revealable, initial: true) { _, target in
            guard let target else { return }
            for group in pane.page.groups where group.collapsed && group.rows.contains(where: { $0.id == target.row }) {
                openGroups.insert(group.id)
            }
        }
        .task(id: flashed) {
            guard let target = flashed else { return }
            try? await Task.sleep(for: .seconds(2))
            guard !Task.isCancelled else { return }
            withAnimation(reduceMotion ? nil : .default) { flashed = nil }
            if model.revealed == target { model.revealed = nil }
        }
    }

    /// A row that only works while the switch right above it is on sits indented under it.
    private func follows(_ row: SettingsRow, in rows: [SettingsRow]) -> Bool {
        guard case let .on(key) = row.enabledWhen, let index = rows.firstIndex(where: { $0.id == row.id }), index > 0,
              case let .preference(above) = rows[index - 1].binding else { return false }
        return above == key
    }

    private func settingsRows(_ rows: [SettingsRow]) -> some View {
        ForEach(rows, id: \.id) { row in
            let landing = model.revealed.flatMap { $0.row == row.id ? $0 : nil }
            SettingsRowView(row: row, model: model, shortcuts: shortcuts, loginItem: loginItem,
                            libraries: libraries, fixLibrary: fixLibrary, focus: $focused)
                .frame(minHeight: MacLayout.settingsRowHeight)
                .padding(.leading, follows(row, in: rows) ? DesignTokens.gapSection : 0)
                .listRowBackground(flashed?.row == row.id ? Color.accentColor.opacity(MacLayout.flashOpacity) : nil)
                .anchor(.measure("settings-search-reveal"), if: ReviewState.requested == .settingsSearch && flashed?.row == row.id)
                .background {
                    if let landing {
                        let isCurrent = { model.revealed == landing }
                        SettingsRevealAnchor(isCurrent: isCurrent) {
                            guard isCurrent() else { return }
                            flashed = landing
                            focused = landing.row
                        }
                        .id(landing.id)
                        .allowsHitTesting(false)
                    }
                }
        }
    }

    /// After Remove: Ibis stops opening at login, shows itself in Finder for the
    /// Bin, and quits, as Mac apps are removed.
    private func finishRemoval() {
        loginItem.setEnabled(false)
        NSWorkspace.shared.activateFileViewerSelecting([Bundle.main.bundleURL])
        NSApp.terminate(nil)
    }
}

/// A laid-out row in the grouped form can reveal itself in its AppKit scroll view.
private struct SettingsRevealAnchor: NSViewRepresentable {
    let isCurrent: () -> Bool
    let didScroll: () -> Void

    func makeNSView(context: Context) -> Anchor { Anchor() }

    func updateNSView(_ view: Anchor, context: Context) {
        view.isCurrent = isCurrent
        view.didScroll = didScroll
    }

    final class Anchor: NSView {
        var isCurrent: (() -> Bool)?
        var didScroll: (() -> Void)?
        private var revealed = false

        override func layout() {
            super.layout()
            guard !revealed else { return }
            DispatchQueue.main.async { [weak self] in self?.reveal() }
        }

        private func reveal() {
            guard !revealed, window != nil, !bounds.isEmpty, let scroll = enclosingScrollView,
                  isCurrent?() == true else { return }
            let clip = scroll.contentView
            let row = convert(bounds, to: clip)
            if row.minY < clip.bounds.minY || row.maxY > clip.bounds.maxY {
                let origin = NSPoint(x: clip.bounds.minX, y: row.midY - clip.bounds.height / 2)
                clip.scroll(to: origin)
                scroll.reflectScrolledClipView(clip)
            }
            revealed = true
            didScroll?()
        }
    }
}

/// Makes the revealed control keyboard-reachable with the system's default
/// keyboard navigation settings. Once focus moves on, the control's usual tab behavior resumes.
private struct SettingsControlFocus: ViewModifier {
    let focus: FocusState<SettingsRowId?>.Binding
    let id: SettingsRowId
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

/// One declared row, drawn by its kind of control. Its values come from the engine,
/// or for a native row from macOS, so a new row of an existing kind needs no Swift.
/// Each row shows its short help line; the longer help is its tooltip.
struct SettingsRowView: View {
    let row: SettingsRow
    @ObservedObject var model: SettingsModel
    @ObservedObject var shortcuts: OpeningShortcuts
    @ObservedObject var loginItem: LoginItem
    @ObservedObject var libraries: LibrarySources
    @ObservedObject var word = WordPane.shared
    @ObservedObject var libreOffice = LibreOfficeAddOn.shared
    let fixLibrary: (PickerFix) -> Void
    let focus: FocusState<SettingsRowId?>.Binding
    @State private var confirmingReset = false

    /// Settings and Welcome draw declared rows with this one view.
    init(row: SettingsRow, model: SettingsModel, shortcuts: OpeningShortcuts, loginItem: LoginItem,
         libraries: LibrarySources, fixLibrary: @escaping (PickerFix) -> Void,
         focus: FocusState<SettingsRowId?>.Binding) {
        self.row = row
        self.model = model
        self.shortcuts = shortcuts
        self.loginItem = loginItem
        self.libraries = libraries
        self.fixLibrary = fixLibrary
        self.focus = focus
    }

    private var title: String { SettingsDeclaration.text(row.label) }
    private var helpLine: String { SettingsDeclaration.text(row.helpLine) }
    private var help: String {
        [SettingsDeclaration.text(row.help), row.settingsKey].compactMap { $0 }.joined(separator: "\n")
    }
    private var locked: Bool { model.busy || shortcuts.saving || libraries.isReplacing }
    private func revealFocus(activate: (() -> Void)? = nil) -> SettingsControlFocus {
        SettingsControlFocus(focus: focus, id: row.id, revealing: model.revealed?.row == row.id, activate: activate)
    }

    /// The declaration dims a row until the switch it depends on is on.
    private var dependencyOff: Bool {
        switch row.enabledWhen {
        case nil: false
        case let .on(key): model.preference(key)?.isOn != true
        }
    }

    var body: some View {
        content
            .disabled(locked || dependencyOff)
            .help(help)
            .contextMenu {
                if let key = row.settingsKey {
                    Button(SettingsDeclaration.text("settings-copy-key")) { copy(key) }
                }
            }
            .accessibilityIdentifier("ibis.settings.\(row.id.rawValue)")
    }

    @ViewBuilder private var content: some View {
        if let updates = model.updates, case let .native(key) = row.binding,
           key == .updates || key == .automaticUpdates || key == .updateChannel {
            SettingsUpdatesRow(row: row, updates: updates, title: title, helpLine: helpLine,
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
                resettable(activate: canToggle ? { isOn.wrappedValue.toggle() } : nil) {
                    Toggle(isOn: isOn) { label }
                        .toggleStyle(.switch)
                        .disabled(!canToggle)
                }
                if row.binding == .native(key: .loginItem) { LoginItemNotice(item: loginItem) }
            }
        case let .choice(_, options, style):
            if let choice {
                let picker = Picker(selection: choice) {
                    ForEach(options, id: \.id) { option in
                        Text(SettingsDeclaration.text(option.label)).tag(option.id)
                    }
                } label: { label }
                resettable {
                    switch style {
                    case .segmented: picker.pickerStyle(.segmented)
                    case .menu: picker.pickerStyle(.menu)
                    case .swatches, .thumbnails, .samples: SettingsLookPicker(options: options, selection: choice, style: style)
                    }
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
                .modifier(revealFocus { model.setEditorEndpoint(!endpoint.on) })
                EditorEndpointDetail(endpoint: endpoint)
            }
        case let .detail(button, target):
            if row.id == .importSettings || row.id == .exportSettings, let button {
                let pick = { model.pickFile(row.id == .importSettings ? .importSettings : .exportSettings) }
                LabeledContent {
                    Button(SettingsDeclaration.text(button), action: pick)
                        .modifier(revealFocus(activate: pick))
                } label: { label }
            } else if button != nil || row.binding == .native(key: .aiPermission)
                || row.id == .backupFolder {
                let open = { model.details.append(target) }
                // A row that sums up a page shows the engine's state word, as Windows and GNOME do.
                let state = model.saved?.rowStates?.first { $0.row == row.id }?.text
                SettingsDisclosure(action: open, value: state) { label }
                    .modifier(revealFocus(activate: open))
            } else {
                SettingsDetailContents(
                    target: target, model: model, fixLibrary: fixLibrary,
                    copyDiagnostics: {
                        model.copyDiagnostics(shortcutRegistered: shortcuts.active != nil && shortcuts.registrationIssue == nil)
                    }
                )
                .focused(focus, equals: row.id)
            }
        case let .status(states):
            if let state = statusState(states) {
                status(state)
                    .onAppear {
                        if row.binding == .native(key: .wordPane) { word.refresh() }
                        if row.binding == .native(key: .libreOffice) { libreOffice.refresh() }
                    }
                    // LibreOffice installs the add-on once the person confirms there, so coming back reads it again.
                    .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
                        if row.binding == .native(key: .libreOffice) { libreOffice.refresh() }
                    }
            }
        case let .action(button):
            if case let .openLink(address) = row.binding, let url = URL(string: address) {
                let activate = { _ = NSWorkspace.shared.open(url) }
                LabeledContent {
                    Button(SettingsDeclaration.text(button), action: activate)
                        .modifier(revealFocus(activate: activate))
                } label: { label }
            } else if case let .action(key) = row.binding {
                actionRow(key, button: button)
                .alert(PickerWords.text(.resetConfirm), isPresented: $confirmingReset) {
                    Button(PickerWords.text(.cancel), role: .cancel) {}
                    Button(PickerWords.text(.resetConfirmButton), role: .destructive) { model.resetAll() }
                } message: {
                    Text(PickerWords.text(.resetConfirmLine))
                }
            }
        case let .text(placeholder):
            SettingsTextRow(saved: model.saved?.unpaywallEmail ?? "",
                            placeholder: placeholder.map { SettingsDeclaration.text($0) } ?? "",
                            submit: model.setUnpaywallEmail, focus: focus, id: row.id) { label }
        }
    }

    @ViewBuilder private func actionRow(_ key: SettingsAction, button: String) -> some View {
        let activate = { perform(key) }
        if row.target != nil {
            SettingsDisclosure(action: activate, value: nil) {
                Text(title).macTextStyle(.body)
                if !helpLine.isEmpty { Text(helpLine).macTextStyle(.subheadline).lineLimit(2).foregroundStyle(.primary) }
            }
            .modifier(revealFocus(activate: activate))
        } else {
            LabeledContent {
                Button(SettingsDeclaration.text(button), action: activate)
                    .modifier(revealFocus(activate: activate))
            } label: {
                Text(title).macTextStyle(.body)
                let line = row.id == .settingsFile ? model.file?.note ?? helpLine : helpLine
                if !line.isEmpty { Text(line).macTextStyle(.subheadline).lineLimit(2).foregroundStyle(.primary) }
            }
        }
    }

    /// A changed row offers one click back to how Ibis came; an unchanged row shows nothing.
    private var resetToDefault: (() -> Void)? {
        if row.binding == .native(key: .loginItem) {
            return loginItem.status.isOn && loginItem.status.canToggle ? { loginItem.setEnabled(false) } : nil
        }
        guard model.saved?.changedRows.contains(row.id) == true else { return nil }
        return { model.apply(.resetRow(row: row.id)) }
    }

    /// The row's control with its reset arrow just before it, so the label keeps its place.
    private func resettable(activate: (() -> Void)? = nil, @ViewBuilder _ control: () -> some View) -> some View {
        LabeledContent {
            HStack(spacing: DesignTokens.gapTight) {
                if let resetToDefault { SettingsResetButton(action: resetToDefault) }
                control().labelsHidden().modifier(revealFocus(activate: activate))
            }
        } label: { label }
    }

    @ViewBuilder private var label: some View {
        Text(title).macTextStyle(.body)
        if !helpLine.isEmpty { Text(helpLine).macTextStyle(.subheadline).lineLimit(2).foregroundStyle(supportingInk) }
    }

    private var isOn: Binding<Bool>? {
        switch row.binding {
        case let .preference(key):
            Binding(get: { model.preference(key)?.isOn ?? false },
                    set: { model.change(key, .boolean($0)) })
        case .native(.loginItem):
            Binding(get: { loginItem.status.isOn }, set: loginItem.setEnabled)
        case .native, .action, .openLink, .pickerKey, .aiApps:
            nil
        }
    }

    private var choice: Binding<String>? {
        guard case let .preference(key) = row.binding else { return nil }
        return Binding(get: { model.preference(key)?.choice ?? "" },
                       set: { if $0 != model.preference(key)?.choice { model.change(key, .string($0)) } })
    }

    private var shortcutRecorder: some View {
        let restore: (() -> Void)? = shortcuts.hasCustomShortcut ? { shortcuts.useDefault() } : nil
        let note: String? = shortcuts.issue.map { PickerWords.text($0) }
        return recorderRow(restore: restore, note: note) {
            OpeningShortcutButton(shortcuts: shortcuts)
        }
    }

    /// A picker command's key: press the button and type the new key, or reset it.
    private func keyRecorder(_ command: PickerActionId) -> some View {
        let key = model.saved?.keys.first { $0.command == command }
        let restore: (() -> Void)? = key?.custom == true ? { model.setKey(command, nil) } : nil
        let note: String? = model.askedKey == command ? model.saved?.keyRefusal : nil
        return recorderRow(restore: restore, note: note) {
            ShortcutRecorder(key: key?.keys.first.flatMap { PickerActionKey($0)?.glyph },
                             recording: model.recordingKey == command, name: title) {
                model.recordKey(for: command)
            }
        }
    }

    /// A shortcut row: its title and note, then the reset arrow while the key is custom, and the recorder.
    private func recorderRow(restore: (() -> Void)?, note: String?,
                             @ViewBuilder recorder: () -> some View) -> some View {
        LabeledContent {
            HStack(spacing: DesignTokens.gapRelated) {
                if let restore { SettingsResetButton(action: restore) }
                recorder().focused(focus, equals: row.id)
            }
        } label: {
            Text(title).macTextStyle(.body)
            if let note {
                SettingsWarning(message: note)
                    .anchor(.measure("settings-shortcut-warning"), if: ReviewState.requested == .settingsShortcutConflict)
            } else if !helpLine.isEmpty {
                Text(helpLine).macTextStyle(.subheadline).lineLimit(2).foregroundStyle(.primary)
            }
        }
    }

    @ViewBuilder private var library: some View {
        LabeledContent {
            if libraries.saved == nil {
                Button(PickerWords.text(.choose)) { fixLibrary(.chooseLibrary) }
                    .focused(focus, equals: row.id)
            } else if let saved = libraries.saved {
                SpotlightSettings(library: saved).focused(focus, equals: row.id)
            }
        } label: {
            SavedLibrarySummary(libraries: libraries)
        }
        FoundLibraryRows(model: model, libraries: libraries)
    }

    /// The state macOS reports for a native status row.
    private func statusState(_ states: [SettingsStatusState]) -> SettingsStatusState? {
        let id: String? = switch row.binding {
        case .native(.pasteAccess):
            model.saved?.preferences.paste != true ? "copying" : model.pasteGranted ? "allowed" : "needed"
        case .native(.wordPane): word.state
        case .native(.libreOffice): libreOffice.state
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
        case .chooseLibrary: fixLibrary(.chooseLibrary)
        case .openSettingsFile: model.openSettingsFile()
        case .copyDiagnostics:
            model.copyDiagnostics(shortcutRegistered: shortcuts.active != nil && shortcuts.registrationIssue == nil)
        case .resetSettings: confirmingReset = true
        case .repairIbis: model.maintain(.repair)
        case .removeIbis: model.maintain(.uninstall)
        case .checkForUpdates, .installUpdate, .restartToUpdate: model.updates?.perform(action)
        case .setEditorEndpoint: model.setEditorEndpoint(model.saved?.editorEndpoint.on != true)
        case .setUpWord: word.setUp()
        case .removeWord: word.remove()
        case .addToLibreOffice: libreOffice.setUp()
        case .revealWordAddIn: word.revealBlockedAddIn()
        case .reloadLibrary: fixLibrary(.reloadLibrary)
        case .openPage: if let target = row.target { model.choose(target) }
        case .openIntegrations: model.choose(row.target ?? .ai)
        case .openOnline: model.choose(.libraries)
        case .openShortcuts: model.choose(.shortcuts)
        case .openCiting: model.choose(.citing)
        case .showScreenAccess:
            if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture") {
                NSWorkspace.shared.open(url)
            }
        case .openLanguageSettings:
            // Language & Region, where Applications sets Ibis's own language.
            if let url = URL(string: "x-apple.systempreferences:com.apple.Localization-Settings.extension"),
               NSWorkspace.shared.open(url) { break }
            NSWorkspace.shared.open(URL(fileURLWithPath: "/System/Applications/System Settings.app"))
        case .chooseDefaultFormat, .chooseDefaultKeyFormat, .chooseCitationLocale, .chooseZoteroProfile, .managePinnedStyles,
             .manageCustomStyles, .manageProjects, .editAppFormats, .openAboutLinks, .viewLicence, .openSourceLicences,
             .importSettings, .exportSettings, .installCli, .copyVersion, .pauseAi,
             .clearHistory, .clearSearchHistory, .resetPickerKeys, .setUnpaywallEmail,
             .openPicker: break
        }
    }
    private func copy(_ text: String) {
        _ = withUtf8(text) { ibis_native_copy_text($0) }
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
    let action: () -> Void

    var body: some View {
        let name = SettingsDeclaration.text("settings-reset-row")
        Button(action: action) {
            Label(name, systemImage: "arrow.uturn.backward").labelStyle(.iconOnly)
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
    let focus: SettingsControlFocus
    var value: String?
    /// Whether a progress bar shows; a nil fraction is indeterminate.
    var progress = false
    var fraction: Double?
    var canAct = true
    var symbol: String?
    let perform: (SettingsAction) -> Void

    var body: some View {
        LabeledContent {
            if progress {
                ProgressView(value: fraction).progressViewStyle(.linear).frame(width: MacLayout.settingsProgressWidth)
                    .accessibilityLabel(Text(SettingsDeclaration.text(state.text, value)))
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
            let text = SettingsDeclaration.text(state.text, value)
            if let symbol { Label(text, systemImage: symbol).macTextStyle(.subheadline).foregroundStyle(.primary) }
            else { Text(text).macTextStyle(.subheadline).foregroundStyle(.primary) }
        }
    }
}

/// The Updates rows follow the updater as it checks, fetches and stages a new version.
private struct SettingsUpdatesRow: View {
    let row: SettingsRow
    @ObservedObject var updates: UpdateStatus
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
                    Toggle(title, isOn: $updates.automatic).toggleStyle(.switch).labelsHidden()
                        .focused(focus, equals: row.id)
                }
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
                Group {
                    switch style {
                    case .segmented: picker.pickerStyle(.segmented).fixedSize()
                    case .menu: picker.pickerStyle(.menu)
                    case .swatches, .thumbnails, .samples:
                        SettingsLookPicker(options: options, selection: $updates.channel, style: style)
                    }
                }
                .labelsHidden()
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
            }
        default:
            EmptyView()
        }
    }

    @ViewBuilder private var label: some View {
        Text(title).macTextStyle(.body)
        if !helpLine.isEmpty {
            Text(helpLine).macTextStyle(.subheadline).lineLimit(2).foregroundStyle(supportingInk)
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

/// A pane's symbol in white on a rounded square of its colour, as System
/// Settings draws its sidebar: one shape and size for every pane.
struct SettingsSidebarIcon: View {
    let pane: SettingsPane

    var body: some View {
        Image(systemName: pane.symbol)
            .imageScale(.small)
            .fontWeight(.semibold)
            .foregroundStyle(.white)
            .frame(width: DesignTokens.iconLead, height: DesignTokens.iconLead)
            .background(tint.gradient, in: RoundedRectangle(cornerRadius: DesignTokens.radiusSmall, style: .continuous))
            .accessibilityHidden(true)
    }

    private var tint: Color {
        let color: NSColor = switch pane.root {
        case .general: .systemGray
        case .libraries: .systemBrown
        case .citing: .systemRed
        case .shortcuts: .systemIndigo
        case .ai: .systemPurple
        case .about: .systemBlue
        default: .systemGray
        }
        return Color(nsColor: color)
    }
}
