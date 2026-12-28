import AppKit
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
    @ObservedObject var libraries: LibrarySources
    let aiAdditions: AiAdditions?
    let reloadLibrary: () -> Void
    @FocusState private var searchFocus: Bool
    @State private var columns = NavigationSplitViewVisibility.all
    @State private var narrow = false
    @State private var detailTitle: String?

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
                if let target = model.details.last {
                    Form {
                        if let notice = model.notice { Text(notice) }
                        if let problem = model.problem { SettingsWarning(message: problem) }
                        SettingsDetailContents(
                            target: target, model: model,
                            copyDiagnostics: {
                                model.copyDiagnostics(shortcutRegistered: shortcuts.active != nil && shortcuts.registrationIssue == nil)
                            },
                            title: { if model.details.last == target { detailTitle = $0 } }
                        )
                        .disabled(model.busy || libraries.isReplacing)
                        .id(target)
                    }
                    .formStyle(.grouped)
                    .environment(\.backgroundMaterial, nil)
                } else {
                    SettingsPaneView(pane: model.pane, model: model, shortcuts: shortcuts, loginItem: loginItem,
                                 libraries: libraries, aiAdditions: aiAdditions, reloadLibrary: reloadLibrary)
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
            .labeledContentStyle(SettingsFormRow())
            .navigationTitle(detailTitle ?? model.pane.title)
            .onChange(of: model.details.last) { _, _ in detailTitle = nil }
            .toolbar {
                if !model.details.isEmpty {
                    ToolbarItem(placement: .navigation) {
                        let back = SettingsDeclaration.text(SettingsDeclaration.onboarding.back)
                        Button { _ = model.details.popLast() } label: {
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
                if model.pane != pane || !model.details.isEmpty { model.choose(pane) }
            case .match(let id): model.highlighted = id
            case nil: break
            }
        }
        return List(selection: selection) {
            if !searchingSettings {
                Section {
                    ForEach(SettingsPane.allCases.filter { $0 != .about }, id: \.self) { pane in
                        sidebarLabel(pane)
                    }
                }
                Section {
                    sidebarLabel(.about)
                }
            } else {
                Text(SettingsDeclaration.text("settings-matching", model.query))
                    .macTextStyle(.headline)
                    .lineLimit(2)
                    .selectionDisabled()
                if model.searching {
                    ProgressView().controlSize(.small)
                } else if let problem = model.searchProblem {
                    Text(problem).foregroundStyle(.secondary)
                } else if model.matches.isEmpty {
                    Text(PickerWords.text(.settingsNoResults, model.query)).foregroundStyle(.secondary)
                    Button(SettingsDeclaration.text("settings-clear-query")) { model.query = ""; searchFocus = true }
                }
                // Results group under their pane, as the sidebar groups panes,
                // so a pane's name and icon are said once, not on every row.
                ForEach(matchGroups, id: \.root) { group in
                    Section {
                        ForEach(group.matches) { match in matchRow(match) }
                    } header: {
                        Label(group.root.title, systemImage: group.root.symbol)
                            .foregroundStyle(supportingInk)
                    }
                }
            }
        }
        .contextMenu(forSelectionType: SidebarRow.self, menu: { _ in }) { _ in
            if searchingSettings { model.revealHighlighted() }
            else if narrow { columns = .detailOnly }
        }
        .accessibilityLabel(Text(PickerWords.text(searchingSettings ? .settingsSearchResults : .settings)))
    }

    private var matchGroups: [(root: SettingsPane, matches: [SettingsMatch])] {
        var groups: [(root: SettingsPane, matches: [SettingsMatch])] = []
        for match in model.matches {
            if let index = groups.firstIndex(where: { $0.root == match.pane }) {
                groups[index].matches.append(match)
            } else {
                groups.append((match.pane, [match]))
            }
        }
        return groups
    }

    private func matchRow(_ match: SettingsMatch) -> some View {
        Button { model.reveal(match) } label: {
            Text(match.title)
                .macTextStyle(.body)
                .multilineTextAlignment(.leading)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, minHeight: DesignTokens.control, alignment: .leading)
                .contentShape(Rectangle())
                .anchor(.systemSelection, if: ReviewState.requested != nil && model.highlighted == match.id)
        }
        .buttonStyle(.plain)
        .id(SidebarRow.match(match.id))
        .tag(SidebarRow.match(match.id))
        .accessibilityLabel(Text(match.title))
        .accessibilityValue(Text(match.pane.title))
    }

    private func sidebarLabel(_ pane: SettingsPane) -> some View {
        Label {
            Text(pane.title)
                .macTextStyle(.body)
                .fontWeight(model.pane == pane ? .semibold : .regular)
                .fixedSize(horizontal: false, vertical: true)
        } icon: {
            Image(systemName: pane.symbol)
                .imageScale(.large)
                .frame(width: DesignTokens.iconLead)
                .anchor(.sidebarIcon(pane.rawValue), if: ReviewState.requested != nil)
        }
        .frame(maxWidth: .infinity, minHeight: DesignTokens.control, alignment: .leading)
        .contentShape(Rectangle())
        // Arrow keys move the selection without hiding the next destination.
        .simultaneousGesture(TapGesture().onEnded {
            if narrow { columns = .detailOnly }
        })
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
    let reloadLibrary: () -> Void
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
                && (model.saved != nil || $0.id == .aiApps || [.native(key: .loginItem), .action(key: .openSettingsFile), .action(key: .openLanguageSettings)].contains($0.binding))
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
                        SettingsWarning(message: problem)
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
                            DisclosureGroup(isExpanded: Binding(
                                get: { openGroups.contains(group.id) },
                                set: { open in
                                    if open { openGroups.insert(group.id) } else { openGroups.remove(group.id) }
                                })) {
                                settingsRows(rows)
                            } label: {
                                Text(SettingsDeclaration.text(group.title ?? "settings-more"))
                                    .macTextStyle(.headline)
                            }
                        } else {
                            settingsRows(rows)
                            if group.id == "appearance", let saved {
                                AppearancePreview(preferences: saved.preferences, row: saved.appearanceSample)
                            }
                        }
                    } header: {
                        // A lone row that names its group says the title itself.
                        if let title = group.title, !group.collapsed,
                           rows.count > 1 || rows.first.map({ SettingsDeclaration.text($0.label) }) != SettingsDeclaration.text(title) {
                            groupHeading(group, title: SettingsDeclaration.text(title), rows: rows)
                        }
                    } footer: {
                        if let footer = group.footer {
                            Text(SettingsDeclaration.text(footer)).macTextStyle(.caption).foregroundStyle(supportingInk)
                        }
                    }
                }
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
                    Button { confirmingPageReset = true } label: {
                        Label(SettingsDeclaration.text(pane.page.reset), systemImage: "arrow.counterclockwise")
                    }
                    .disabled(model.busy || shortcuts.saving)
                }
            }
        }
        .formStyle(.grouped)
        .environment(\.backgroundMaterial, nil)
        .task(id: pane) {
            if pane == .shortcuts {
                previewKeys = (try? await PreviewClient(engine: model.engine).keys().shortcuts) ?? []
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
                model.resetPage(pane)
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

    private func groupHeading(_ group: SettingsGroup, title: String, rows: [SettingsRow]) -> some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
            HStack(spacing: DesignTokens.gapRelated) {
                if let symbol = group.headingSymbol {
                    Image(systemName: symbol)
                        .frame(width: DesignTokens.iconControl)
                        .accessibilityHidden(true)
                }
                Text(title)
            }
            .macTextStyle(.headline)
            .foregroundStyle(.primary)
            if pane == .shortcuts, group.id == pane.page.groups.first?.id, let first = rows.first {
                Text(SettingsDeclaration.text(first.helpLine))
                    .macTextStyle(.subheadline)
                    .foregroundStyle(supportingInk)
            }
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
                            libraries: libraries, reloadLibrary: reloadLibrary, focus: $focused)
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
/// A row's longer help and its settings key stay available in its tooltip.
struct SettingsRowView: View {
    let row: SettingsRow
    @ObservedObject var model: SettingsModel
    @ObservedObject var shortcuts: OpeningShortcuts
    @ObservedObject var loginItem: LoginItem
    @ObservedObject var libraries: LibrarySources
    let reloadLibrary: () -> Void
    let focus: FocusState<SettingsRowId?>.Binding
    /// Only Welcome supplies this value. Replay shows the saved choices.
    var welcomeFirstRun: Bool?
    private var offersReset: Bool { welcomeFirstRun == nil }
    @State private var confirmingReset = false

    private var title: String { SettingsDeclaration.text(row.label) }
    private var helpLine: String {
        if let firstRun = welcomeFirstRun {
            if row.id == .paste {
                return Self.pasteHelp(row, firstRun: firstRun, asked: PermissionHelper.shared.asked,
                                      enabled: model.saved?.preferences.paste == true,
                                      granted: model.pasteGranted, limited: model.pasteLimited)
            }
            return SettingsDeclaration.text(row.helpLine)
        }
        return row.inlineHelp.map { SettingsDeclaration.text($0) } ?? ""
    }
    private var help: String {
        [SettingsDeclaration.text(row.help), row.settingsKey].compactMap { $0 }.joined(separator: "\n")
    }
    private var locked: Bool { model.busy || shortcuts.saving || libraries.isReplacing }
    private func revealFocus(activate: (() -> Void)? = nil) -> SettingsControlFocus {
        SettingsControlFocus(focus: focus, id: row.id, revealing: model.revealed?.row == row.id, activate: activate)
    }

    var body: some View {
        content
            .disabled(locked || !model.dependencyMet(for: row))
            .help(help)
            .contextMenu {
                if let key = row.settingsKey {
                    Button(SettingsDeclaration.text("settings-copy-key")) { _ = Diagnostics.copy(key) }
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
                    BareSwitch(isOn: isOn) { label }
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
                } label: { label }.labelsHidden()
                resettable {
                    picker.settingsChoiceStyle(style)
                }
            }
        case .shortcut:
            if case let .pickerKey(command) = row.binding { keyRecorder(command) } else { shortcutRecorder }
        case let .library(choose):
            library(choose: choose)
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
            } else if button != nil || row.binding == .detailLink {
                let open = { model.details.append(target) }
                // A row that sums up a page shows the engine's state word, as Windows and GNOME do.
                let state = model.saved?.rowStates?.first { $0.row == row.id }?.text
                SettingsDisclosure(action: open, value: state) { label }
                    .modifier(revealFocus(activate: open))
            } else {
                SettingsDetailContents(
                    target: target, model: model,
                    copyDiagnostics: {
                        model.copyDiagnostics(shortcutRegistered: shortcuts.active != nil && shortcuts.registrationIssue == nil)
                    }
                )
                .focused(focus, equals: row.id)
            }
        case let .integration(app):
            IntegrationRow(row: row, pane: IntegrationPane.forApp(app))
                .focused(focus, equals: row.id)
        case let .status(states):
            if let state = statusState(states) { status(state) }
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
        case let .text(placeholder):
            SettingsTextRow(saved: model.saved?.unpaywallEmail ?? "",
                            placeholder: placeholder.map { SettingsDeclaration.text($0) } ?? "",
                            submit: model.setUnpaywallEmail, focus: focus, id: row.id) { label }
        }
    }

    @ViewBuilder private func actionRow(_ key: SettingsButtonCommand, button: String) -> some View {
        let activate = { perform(key) }
        LabeledContent {
            Button(SettingsDeclaration.text(button), role: key == .removeIbis || key == .resetSettings ? .destructive : nil,
                   action: activate)
                .modifier(revealFocus(activate: activate))
        } label: {
            label(row.id == .settingsFile ? model.file?.note ?? helpLine : helpLine)
        }
    }

    /// A changed row offers one click back to how Ibis came; an unchanged row shows nothing.
    private var resetToDefault: (() -> Void)? {
        guard offersReset else { return nil }
        if row.binding == .native(key: .loginItem) {
            return loginItem.canResetToDefault ? { loginItem.resetToDefault() } : nil
        }
        guard model.saved?.changedRows.contains(row.id) == true else { return nil }
        return { model.apply(.resetRow(row: row.id)) }
    }

    /// The row's control with its reset arrow just before it, so the label keeps its place.
    private func resettable(activate: (() -> Void)? = nil, @ViewBuilder _ control: () -> some View) -> some View {
        LabeledContent {
            HStack(spacing: DesignTokens.gapTight) {
                if let resetToDefault { SettingsResetButton(action: resetToDefault) }
                control().modifier(revealFocus(activate: activate))
            }
        } label: { label }
    }

    private var label: some View { label(helpLine) }

    @ViewBuilder private func label(_ line: String) -> some View {
        Text(title).macTextStyle(.body)
        if !line.isEmpty {
            Text(line).macTextStyle(.subheadline)
                .lineLimit(offersReset || row.id == .paste ? nil : 2)
                .fixedSize(horizontal: false, vertical: true)
                .foregroundStyle(supportingInk)
        }
    }

    private var isOn: Binding<Bool>? {
        switch row.binding {
        case let .preference(key):
            Binding(get: { model.preference(key)?.isOn ?? false },
                    set: { model.change(key, .boolean($0)) })
        case .native(.loginItem):
            Binding(get: { loginItem.status.isOn }, set: loginItem.setEnabled)
        case .native, .action, .pickerKey, .control, .detailLink:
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
                if offersReset, let restore { SettingsResetButton(action: restore) }
                recorder().focused(focus, equals: row.id)
            }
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
        guard case let .status(states) = SettingsDeclaration.pasteAccess.control,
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

    private func perform(_ action: SettingsButtonCommand) {
        switch action {
        case .openSettingsFile: model.openSettingsFile()
        case .copyDiagnostics:
            model.copyDiagnostics(shortcutRegistered: shortcuts.active != nil && shortcuts.registrationIssue == nil)
        case .resetSettings: confirmingReset = true
        case .repairIbis: model.maintain(.repair)
        case .removeIbis: model.maintain(.uninstall)
        case .reloadLibrary: reloadLibrary()
        case .openLanguageSettings:
            // Language & Region, where Applications sets Ibis's own language.
            if let url = URL(string: "x-apple.systempreferences:com.apple.Localization-Settings.extension"),
               NSWorkspace.shared.open(url) { break }
            NSWorkspace.shared.open(URL(fileURLWithPath: "/System/Applications/System Settings.app"))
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
    let action: () -> Void

    var body: some View {
        let name = SettingsDeclaration.text("settings-reset-row")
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
                    BareSwitch(title, isOn: $updates.automatic)
                        .focused(focus, equals: row.id)
                }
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
