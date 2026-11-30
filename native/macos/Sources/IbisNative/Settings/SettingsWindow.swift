import AppKit
import CIbisNative
import SwiftUI

@MainActor
final class NativeSettingsWindow: NSWindowController, NSWindowDelegate, NSSearchFieldDelegate {
    private let preferences: NativePreferences
    private let shortcuts: OpeningShortcuts
    private let loginItem: LoginItem
    let searchField = NSSearchField()
    private let libraryButton = SettingsLibraryButton()
    private weak var searchOpener: NSResponder?
    private var searchAnnouncement: Task<Void, Never>?

    private let sessionLibrary: () -> SettingsSessionLibrary?
    private let openLibrary: (NSWindow, URL?) -> Void

    init(engine: EngineClient, shortcuts: OpeningShortcuts, loginItem: LoginItem,
         chooseLibrary: @escaping (NSWindow, URL?) -> Void = { _, _ in },
         sessionLibrary: @escaping () -> SettingsSessionLibrary? = { nil }, applied: @escaping (SettingsResult, Bool) -> Void) {
        self.shortcuts = shortcuts
        self.loginItem = loginItem
        self.sessionLibrary = sessionLibrary
        self.openLibrary = chooseLibrary
        let preferences = NativePreferences(engine: engine) { [weak shortcuts] saved, resetText in
            shortcuts?.restore(saved.shortcut)
            applied(saved, resetText)
        }
        self.preferences = preferences
        let window = SettingsHostWindow(shortcuts: shortcuts)
        window.isReleasedWhenClosed = false
        super.init(window: window)
        // AppKit's own sidebar item, so macOS draws its inset, floating sidebar.
        let sidebar = NSHostingController(rootView: SettingsSidebar(
            preferences: preferences, searchField: searchField,
            select: { [weak self] pane in self?.select(pane) },
            reveal: { [weak self] row in self?.reveal(row) }
        ).modifier(SettingsScale(preferences: preferences)))
        let detail = NSHostingController(rootView: NativeSettingsForm(
            preferences: preferences, shortcuts: shortcuts, loginItem: loginItem, libraryButton: libraryButton,
            reveal: { [weak self] row in self?.reveal(row) }
        ).modifier(SettingsScale(preferences: preferences)))
        sidebar.sizingOptions = []
        detail.sizingOptions = []
        let split = NSSplitViewController()
        let sidebarItem = NSSplitViewItem(sidebarWithViewController: sidebar)
        sidebarItem.minimumThickness = 200
        sidebarItem.maximumThickness = 260
        sidebarItem.canCollapse = false
        sidebarItem.allowsFullHeightLayout = true
        split.addSplitViewItem(sidebarItem)
        split.addSplitViewItem(NSSplitViewItem(viewController: detail))
        window.contentViewController = split
        window.setContentSize(NSSize(width: 720, height: 520))
        window.center()
        window.delegate = self
        let prompt = PickerWords.text(.settingsSearch)
        searchField.placeholderString = prompt
        searchField.setAccessibilityLabel(prompt)
        searchField.sendsSearchStringImmediately = true
        searchField.delegate = self
        searchField.target = self
        searchField.action = #selector(searchChanged)
        libraryButton.bezelStyle = .rounded
        libraryButton.target = self
        libraryButton.action = #selector(requestLibraryChoice)
        libraryButton.setAccessibilityIdentifier("ibis.settings.library")
        libraryButton.focusIfRequested = { [weak self] in self?.focusRevealedLibraryAction() }
        window.find = { [weak self] in self?.beginSearch() }
        select(.start)
    }

    required init?(coder: NSCoder) { nil }

    override func showWindow(_ sender: Any?) {
        super.showWindow(sender)
        window?.makeKeyAndOrderFront(sender)
        // The search field waits for ⌘F or a click, rather than taking focus on open.
        DispatchQueue.main.async { [weak self] in
            guard let self, self.window?.firstResponder === self.searchField.currentEditor() else { return }
            self.window?.makeFirstResponder(nil)
        }
        preferences.refreshPasteAccess()
        loginItem.refresh()
        preferences.sessionLibrary = sessionLibrary()
        preferences.read()
    }

    func windowDidBecomeKey(_ notification: Notification) {
        preferences.sessionLibrary = sessionLibrary()
        preferences.refreshPasteAccess()
        loginItem.refresh()
        libraryButton.requestPendingFocus()
    }
    func windowDidResignKey(_ notification: Notification) { shortcuts.cancelRecording() }
    func windowDidEndSheet(_ notification: Notification) {
        guard window?.isVisible == true, preferences.pane == .library else { return }
        preferences.revealed = .library
    }
    func windowWillClose(_ notification: Notification) {
        clearSearch(endInteraction: true)
        preferences.revealed = nil
    }

    func showPaste() { reveal(.paste) }

    func show(_ pane: SettingsPane) {
        select(pane)
        showWindow(nil)
    }
    var libraryExtensions: [String] { preferences.saved?.libraryExtensions ?? [] }
    func setLibraryBusy(_ busy: Bool) { preferences.libraryBusy = busy }
    func didSelectLibrary(_ saved: SettingsResult) {
        preferences.sessionLibrary = sessionLibrary()
        preferences.confirmLibrary(saved)
    }
    func didRejectLibrary(_ error: Error) { preferences.libraryProblem = pickerError(error) }

    private func focusRevealedLibraryAction() {
        guard preferences.pane == .library, preferences.revealed == .library,
              let window, libraryButton.window === window, libraryButton.isEnabled else { return }
        window.makeFirstResponder(libraryButton)
        if window.firstResponder === libraryButton { preferences.revealed = nil }
    }

    @objc private func requestLibraryChoice() {
        guard let window else { return }
        let library = preferences.saved?.library
        let missing = library?.missing == true ? library?.file.map(URL.init(fileURLWithPath:)) : nil
        openLibrary(window, missing)
    }

    private func select(_ pane: SettingsPane, revealing row: SettingsSearchRow? = nil) {
        shortcuts.cancelRecording()
        clearSearch(endInteraction: true)
        preferences.pane = pane
        preferences.revealed = row
        window?.title = pane.title
    }

    private func beginSearch() {
        if window?.firstResponder !== searchField.currentEditor() {
            searchOpener = window?.firstResponder
        }
        window?.makeFirstResponder(searchField)
        searchField.selectText(nil)
    }

    private func clearSearch(endInteraction: Bool) {
        searchAnnouncement?.cancel()
        searchField.stringValue = ""
        searchField.currentEditor()?.string = ""
        if !preferences.search.query.isEmpty { preferences.search.update("") }
        if endInteraction {
            if searchField.currentEditor() != nil { window?.makeFirstResponder(nil) }
            searchOpener = nil
        }
    }

    @objc private func searchChanged(_ sender: NSSearchField) {
        guard sender.stringValue != preferences.search.query else { return }
        if !sender.stringValue.isEmpty, preferences.revealed != nil { preferences.revealed = nil }
        preferences.search.update(sender.stringValue)
        searchAnnouncement?.cancel()
        if preferences.search.isSearching, NSWorkspace.shared.isVoiceOverEnabled {
            searchAnnouncement = Task { [weak self] in
                try? await Task.sleep(for: .milliseconds(350))
                if !Task.isCancelled { self?.announceSearchHighlight() }
            }
        }
    }

    func controlTextDidChange(_ notification: Notification) {
        if let sender = notification.object as? NSSearchField { searchChanged(sender) }
    }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy commandSelector: Selector) -> Bool {
        guard control === searchField, !textView.hasMarkedText() else { return false }
        switch commandSelector {
        case #selector(NSResponder.moveDown(_:)), #selector(NSResponder.moveUp(_:)):
            guard preferences.search.isSearching else { return false }
            let previous = preferences.search.highlighted
            preferences.search.move(commandSelector == #selector(NSResponder.moveDown(_:)) ? 1 : -1)
            if preferences.search.highlighted != previous {
                searchAnnouncement?.cancel()
                announceSearchHighlight()
            }
        case #selector(NSResponder.insertNewline(_:)):
            guard preferences.search.isSearching else { return false }
            if NSApp.currentEvent?.isARepeat != true, let row = preferences.search.highlighted { reveal(row) }
        case #selector(NSResponder.cancelOperation(_:)):
            if preferences.search.query.isEmpty {
                let opener = searchOpener
                clearSearch(endInteraction: true)
                if let opener { window?.makeFirstResponder(opener) }
            } else {
                clearSearch(endInteraction: false)
            }
        default: return false
        }
        return true
    }

    private func announceSearchHighlight() {
        guard window?.isKeyWindow == true, window?.firstResponder === searchField.currentEditor() else { return }
        let message = preferences.search.highlighted.map { "\($0.title), \($0.pane.title)" }
            ?? PickerWords.text(.settingsNoResults, preferences.search.query)
        NSAccessibility.post(element: searchField, notification: .announcementRequested, userInfo: [
            .announcement: message, .priority: NSAccessibilityPriorityLevel.medium.rawValue
        ])
    }

    private func reveal(_ row: SettingsSearchRow) { select(row.pane, revealing: row) }
}

@MainActor
private final class SettingsHostWindow: NSWindow {
    private let shortcuts: OpeningShortcuts
    var find: (() -> Void)?

    init(shortcuts: OpeningShortcuts) {
        self.shortcuts = shortcuts
        super.init(contentRect: NSRect(x: 0, y: 0, width: 720, height: 520),
                   styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
                   backing: .buffered, defer: false)
        contentMinSize = NSSize(width: 640, height: 400)
        titlebarAppearsTransparent = true
        // A toolbar, as System Settings has, so the sidebar floats beside the content.
        toolbar = NSToolbar(identifier: "Settings")
        toolbarStyle = .unified
    }

    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if shortcuts.recordKey(event) { return true }
        if event.modifierFlags.intersection([.command, .option, .control, .shift]) == [.command],
           event.charactersIgnoringModifiers?.lowercased() == "f",
           (firstResponder as? NSTextInputClient)?.hasMarkedText() != true {
            find?()
            return true
        }
        return super.performKeyEquivalent(with: event)
    }

    override func sendEvent(_ event: NSEvent) {
        if event.type == .leftMouseDown || event.type == .rightMouseDown { shortcuts.cancelRecording() }
        if !shortcuts.recordKey(event) { super.sendEvent(event) }
    }
}

@MainActor
final class NativePreferences: ObservableObject {
    @Published private(set) var saved: SettingsResult?
    @Published private(set) var busy = false
    @Published private(set) var problem: String?
    @Published private(set) var pasteGranted = false
    @Published var pane: SettingsPane = .start
    @Published var search = SettingsSearch()
    @Published var revealed: SettingsSearchRow?
    /// The row a search led to, tinted for a moment.
    @Published var flashed: SettingsSearchRow?
    @Published var libraryBusy = false {
        didSet { if libraryBusy { libraryProblem = nil } }
    }
    @Published var libraryProblem: String?
    /// A launch override lasts for this session, independently of the saved source.
    @Published var sessionLibrary: SettingsSessionLibrary?
    private var libraryRevision = 0
    private let engine: EngineClient
    private let applied: (SettingsResult, Bool) -> Void

    init(engine: EngineClient, applied: @escaping (SettingsResult, Bool) -> Void) {
        self.engine = engine
        self.applied = applied
    }

    func read() { send(.readOnly) }

    func refreshPasteAccess() { pasteGranted = ibis_native_paste_granted() }

    func openPasteAccess() {
        refreshPasteAccess()
        guard saved?.paste == true, !pasteGranted else { return }
        PermissionHelper.shared.show { [weak self] in self?.refreshPasteAccess() }
    }

    func change(appearance: Appearance? = nil, density: Density? = nil, largerText: Bool? = nil, paste: Bool? = nil,
                searchGlyph: SearchGlyph? = nil) {
        guard saved != nil else { return }
        send(.patch(appearance: appearance, density: density, largerText: largerText, paste: paste,
                    searchGlyph: searchGlyph), confirming: { saved in
            (appearance == nil || saved.appearance == appearance)
                && (density == nil || saved.density == density)
                && (largerText == nil || saved.largerText == largerText)
                && (paste == nil || saved.paste == paste)
                && (searchGlyph == nil || saved.searchGlyph == searchGlyph)
        })
    }

    func confirmLibrary(_ reply: SettingsResult) {
        libraryRevision += 1
        useSaved(reply, resetText: false)
    }

    private func useSaved(_ reply: SettingsResult, resetText: Bool) {
        saved = reply
        applied(reply, resetText)
    }

    private func send(_ request: SettingsRequest, confirming matches: (@Sendable (SettingsResult) -> Bool)? = nil) {
        guard !busy else { return }
        busy = true
        problem = nil
        let revision = libraryRevision
        Task {
            defer { busy = false }
            do {
                let reply = try await engine.settings(request, confirming: matches)
                if revision == libraryRevision {
                    useSaved(reply, resetText: request.largerText != nil && matches?(reply) == true)
                } else if let matches {
                    // A concurrent source choice supplied a newer snapshot. Refresh after both writes.
                    let latestRevision = libraryRevision
                    guard let latest = try? await engine.settings(.readOnly),
                          latestRevision == libraryRevision else { return }
                    useSaved(latest, resetText: request.largerText != nil && matches(latest))
                }
            } catch {
                let latestRevision = libraryRevision
                if matches != nil {
                    let latest = try? await engine.settings(.readOnly)
                    if latestRevision == libraryRevision {
                        if let latest { useSaved(latest, resetText: false) }
                        else if revision == libraryRevision { saved = nil }
                    }
                } else {
                    guard revision == libraryRevision else { return }
                    saved = nil
                }
                problem = PickerWords.text(matches != nil && saved != nil ? .settingsSaveFailed : .settingsReadFailed)
            }
        }
    }
}

private struct SettingsScale: ViewModifier {
    @ObservedObject var preferences: NativePreferences

    func body(content: Content) -> some View {
        let scale: CGFloat = preferences.saved?.largerText == true ? 1.25 : 1
        GeometryReader { viewport in
            // Lay out the controls in the space that will be visible after scaling.
            content
                .frame(width: viewport.size.width / scale, height: viewport.size.height / scale)
                .scaleEffect(scale, anchor: .topLeading)
        }
        .clipped()
    }
}

private struct SettingsSearchHost: NSViewRepresentable {
    let field: NSSearchField

    func makeNSView(context: Context) -> NSSearchField { field }
    func updateNSView(_ field: NSSearchField, context: Context) {}
}

private struct SettingsLibraryButtonHost: NSViewRepresentable {
    @Environment(\.isEnabled) private var enabled
    let button: SettingsLibraryButton
    let title: String

    func makeNSView(context: Context) -> SettingsLibraryButton { button }
    func updateNSView(_ button: SettingsLibraryButton, context: Context) {
        if button.title != title { button.title = title }
        if button.isEnabled != enabled { button.isEnabled = enabled }
    }
}

private final class SettingsLibraryButton: NSButton {
    var focusIfRequested: (() -> Void)?

    override var isEnabled: Bool {
        didSet { if isEnabled { requestPendingFocus() } }
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        requestPendingFocus()
    }

    // The representable can be created before the window can accept its responder.
    func requestPendingFocus() {
        guard isEnabled, window != nil else { return }
        Task { @MainActor [weak self] in self?.focusIfRequested?() }
    }

    // A Settings search can focus this action with Keyboard navigation off.
    override var acceptsFirstResponder: Bool { isEnabled }

    override func keyDown(with event: NSEvent) {
        let modifiers = event.modifierFlags.intersection([.command, .option, .control, .shift])
        guard event.charactersIgnoringModifiers == " ", modifiers.isEmpty else {
            super.keyDown(with: event)
            return
        }
        if !event.isARepeat { performClick(nil) }
    }
}

/// The panes, or while searching the settings that match, under the search field.
private struct SettingsSidebar: View {
    @ObservedObject var preferences: NativePreferences
    let searchField: NSSearchField
    let select: (SettingsPane) -> Void
    let reveal: (SettingsSearchRow) -> Void

    var body: some View {
        Group {
            if preferences.search.isSearching {
                searchResults.onAppear { preferences.flashed = nil }
            } else {
                List(selection: Binding<SettingsPane?>(
                    get: { preferences.pane },
                    set: { pane in if let pane { select(pane) } }
                )) {
                    ForEach(SettingsPane.allCases, id: \.self) { pane in
                        Label {
                            Text(pane.title).lineLimit(2).fixedSize(horizontal: false, vertical: true)
                        } icon: {
                            SettingsPaneIcon(pane: pane)
                        }
                        .tag(pane)
                    }
                }
                .listStyle(.sidebar)
            }
        }
        .safeAreaInset(edge: .top, spacing: 0) {
            SettingsSearchHost(field: searchField)
                .frame(height: 28)
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
        }
    }

    private var searchResults: some View {
        List {
            if preferences.search.matches.isEmpty {
                Text(PickerWords.text(.settingsNoResults, preferences.search.query))
                    .foregroundStyle(.secondary)
            }
            ForEach(preferences.search.matches) { row in
                SearchResultRow(row: row, highlighted: row == preferences.search.highlighted) { reveal(row) }
            }
        }
        .listStyle(.sidebar)
        .accessibilityLabel(Text(PickerWords.text(.settingsSearchResults)))
    }
}

/// The chosen pane's settings, as System Settings shows one pane.
private struct NativeSettingsForm: View {
    @ObservedObject var preferences: NativePreferences
    @ObservedObject var shortcuts: OpeningShortcuts
    @ObservedObject var loginItem: LoginItem
    @FocusState private var focused: SettingsSearchRow?
    @AccessibilityFocusState(for: .voiceOver) private var spoken: SettingsSearchRow?
    let libraryButton: SettingsLibraryButton
    let reveal: (SettingsSearchRow) -> Void

    var body: some View { detail }

    private var detail: some View {
        ScrollViewReader { scroll in
            settingsForm
                .id(preferences.pane)
                .task(id: revealWhenAvailable) {
                    guard let target = revealWhenAvailable else { return }
                    await Task.yield()
                    guard !Task.isCancelled else { return }
                    scroll.scrollTo(target, anchor: .center)
                    preferences.flashed = target
                    if target == .library {
                        libraryButton.requestPendingFocus()
                        return
                    }
                    focused = target
                    spoken = target
                    preferences.revealed = nil
                }
                .task(id: preferences.flashed) {
                    guard preferences.flashed != nil else { return }
                    try? await Task.sleep(for: .seconds(2))
                    if !Task.isCancelled { preferences.flashed = nil }
                }
        }
    }

    private var revealWhenAvailable: SettingsSearchRow? {
        guard let target = preferences.revealed else { return nil }
        if target == .loginItem { return target }
        guard preferences.saved != nil, !preferences.busy, !shortcuts.saving, !preferences.libraryBusy else { return nil }
        return target
    }

    private var settingsForm: some View {
        Form {
            if preferences.pane == .start { overview }
            if let saved = preferences.saved {
                Group {
                    switch preferences.pane {
                    case .start:
                        EmptyView()
                    case .general:
                        shortcutSection
                        pasteSection(saved)
                    case .appearance:
                        // The controls first, then their effect on two rows.
                        pickerSection(saved)
                        Section {
                            AppearancePreview(appearance: saved.appearance, density: saved.density,
                                              searchGlyph: saved.searchGlyph)
                                .frame(maxWidth: 420)
                                .frame(maxWidth: .infinity)
                                .padding(.vertical, 8)
                        }
                    case .library:
                        librarySection(saved)
                    }
                }
                .disabled(preferences.busy || shortcuts.saving || preferences.libraryBusy)
            }
            if preferences.pane == .general { loginItemSection }

            if let problem = preferences.problem {
                Section {
                    if preferences.saved == nil {
                        LabeledContent {
                            Button(PickerWords.text(.tryAgain)) { preferences.read() }
                        } label: {
                            Text(problem).foregroundStyle(.secondary)
                        }
                    } else {
                        Text(problem).foregroundStyle(.secondary)
                    }
                }
            } else if preferences.busy && preferences.saved == nil {
                ProgressView().controlSize(.small).frame(maxWidth: .infinity)
            }
        }
        .formStyle(.grouped)
    }

    private var overview: some View {
        let waiting = preferences.busy && preferences.saved == nil
        let loading = waiting ? PickerWords.text(.settingsLoading) : nil
        return SettingsOverview(
            shortcut: shortcuts.active?.label ?? loading ?? PickerWords.text(.shortcutNotAssigned),
            paste: pasteReadiness.wording.map { PickerWords.text($0) } ?? loading,
            library: librarySummary ?? loading,
            appearance: appearanceSummary ?? loading,
            reveal: reveal
        )
    }

    private var pasteReadiness: SettingsPasteReadiness {
        SettingsPasteReadiness(savedPaste: preferences.saved?.paste, pasteGranted: preferences.pasteGranted)
    }

    private var librarySummary: String? {
        if let session = preferences.sessionLibrary { return session.summary }
        guard let saved = preferences.saved else { return nil }
        guard let library = saved.library else { return PickerWords.text(.noLibrarySelected) }
        return library.missing ? PickerWords.text(.libraryMissing, library.name) : library.name
    }

    private var appearanceSummary: String? {
        guard let saved = preferences.saved else { return nil }
        let theme: PickerWord = switch saved.appearance {
        case .system: .system
        case .light: .light
        case .dark: .dark
        }
        let size: PickerWord = saved.largerText ? .largerText : .settingsStandardText
        return "\(PickerWords.text(theme)) · \(PickerWords.text(size))"
    }

    private var loginItemSection: some View {
        Section {
            destination(.loginItem) {
                control(.loginItem) {
                    Toggle(isOn: Binding(get: { loginItem.status.isOn }, set: loginItem.setEnabled)) {
                        Text(SettingsSearchRow.loginItem.title)
                        Text(PickerWords.text(.loginItemDescription))
                    }
                    .toggleStyle(.switch)
                    .disabled(!loginItem.status.canToggle)
                }
            }
            LoginItemNotice(item: loginItem)
        }
    }

    private func control(_ row: SettingsSearchRow, @ViewBuilder content: () -> some View) -> some View {
        content().focused($focused, equals: row)
            .accessibilityFocused($spoken, equals: row)
            .accessibilityIdentifier("ibis.settings.\(row.rawValue)")
    }

    private func destination(_ row: SettingsSearchRow, @ViewBuilder content: () -> some View) -> some View {
        content().id(row)
            .listRowBackground(row == preferences.flashed ? Color.accentColor.opacity(0.14) : nil)
    }

    private func librarySection(_ saved: SettingsResult) -> some View {
        let action: PickerWord = if saved.library?.missing == true {
            .findSource
        } else if saved.library != nil {
            .settingsReplaceLibrary
        } else {
            .choose
        }
        return Section {
            destination(.library) {
                VStack(alignment: .leading, spacing: 10) {
                    SettingsLibrarySources(saved: saved.library, session: preferences.sessionLibrary,
                                           problem: preferences.libraryProblem,
                                           savedTitle: PickerWords.text(.settingsSavedSource),
                                           sessionTitle: PickerWords.text(.settingsSessionSource))
                    SettingsLibraryButtonHost(button: libraryButton, title: PickerWords.text(action))
                        .fixedSize()
                }
            }
            if preferences.libraryBusy { ProgressView().controlSize(.small) }
        }
    }

    private var shortcutSection: some View {
        Section(PickerWords.text(.shortcuts)) {
            destination(.shortcut) {
                LabeledContent {
                    HStack(spacing: 8) {
                        if shortcuts.hasCustomShortcut {
                            Button(PickerWords.text(.restoreShortcut)) { shortcuts.useDefault() }
                                .buttonStyle(.link)
                        }
                        let label = shortcuts.active?.label ?? PickerWords.text(.shortcutNotAssigned)
                        control(.shortcut) {
                            Button { shortcuts.beginRecording() } label: {
                                Text(shortcuts.recording ? PickerWords.text(.recordShortcut) : label)
                                    .monospaced(!shortcuts.recording && shortcuts.active != nil)
                                    .frame(minWidth: 96)
                            }
                            .accessibilityLabel(Text(SettingsSearchRow.shortcut.title))
                            .accessibilityValue(Text(shortcuts.recording ? PickerWords.text(.recordShortcut) : label))
                        }
                    }
                } label: {
                    Text(SettingsSearchRow.shortcut.title)
                    if let issue = shortcuts.issue { Text(PickerWords.text(issue)) }
                }
            }
        }
    }

    private func pasteSection(_ saved: SettingsResult) -> some View {
        let title = SettingsSearchRow.paste.title
        let readiness = pasteReadiness.wording.map { PickerWords.text($0) }
        return Section(PickerWords.text(.pasteSettings)) {
            destination(.paste) {
                control(.paste) {
                    Toggle(isOn: Binding(
                        get: { preferences.saved?.paste ?? saved.paste }, set: { preferences.change(paste: $0) }
                    )) {
                        Text(title)
                        if let readiness { Text(readiness).foregroundStyle(.secondary) }
                    }
                    .toggleStyle(.switch)
                    .focusable()
                    .onKeyPress(.space) {
                        preferences.change(paste: !(preferences.saved?.paste ?? saved.paste))
                        return .handled
                    }
                    .accessibilityLabel(Text(readiness.map { "\(title). \($0)" } ?? title))
                }
            }
            if pasteReadiness == .accessNeeded {
                VStack(alignment: .leading, spacing: 8) {
                    Text(PickerWords.text(.pasteNeedsAccess)).foregroundStyle(.secondary)
                    Text(PickerWords.text(.pasteTryAgain)).foregroundStyle(.secondary)
                    Button(PickerWords.text(.openSystemSettings)) { preferences.openPasteAccess() }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            } else if pasteReadiness == .copyOnly {
                Text(PickerWords.text(.copyMode)).foregroundStyle(.secondary)
            }
        }
    }

    private func pickerSection(_ saved: SettingsResult) -> some View {
        Section(PickerWords.text(.pickerPreferences)) {
            destination(.appearance) {
                control(.appearance) {
                    Picker(SettingsSearchRow.appearance.title, selection: Binding(
                        get: { preferences.saved?.appearance ?? saved.appearance }, set: { preferences.change(appearance: $0) }
                    )) {
                        Text(PickerWords.text(.system)).tag(Appearance.system)
                        Text(PickerWords.text(.light)).tag(Appearance.light)
                        Text(PickerWords.text(.dark)).tag(Appearance.dark)
                    }
                    .pickerStyle(.segmented)
                }
            }
            destination(.searchGlyph) {
                control(.searchGlyph) {
                    Picker(SettingsSearchRow.searchGlyph.title, selection: Binding(
                        get: { preferences.saved?.searchGlyph ?? saved.searchGlyph },
                        set: { preferences.change(searchGlyph: $0) }
                    )) {
                        Text(PickerWords.text(.searchGlyphBird)).tag(SearchGlyph.bird)
                        Text(PickerWords.text(.searchGlyphMagnifier)).tag(SearchGlyph.magnifier)
                        Text(PickerWords.text(.searchGlyphNone)).tag(SearchGlyph.none)
                    }
                }
            }
            destination(.density) {
                control(.density) {
                    Picker(SettingsSearchRow.density.title, selection: Binding(
                        get: { preferences.saved?.density ?? saved.density }, set: { preferences.change(density: $0) }
                    )) {
                        Text(PickerWords.text(.compact)).tag(Density.compact)
                        Text(PickerWords.text(.comfortable)).tag(Density.comfortable)
                    }
                }
            }
            destination(.largerText) {
                control(.largerText) {
                    Toggle(SettingsSearchRow.largerText.title, isOn: Binding(
                        get: { preferences.saved?.largerText ?? saved.largerText }, set: { preferences.change(largerText: $0) }
                    ))
                    .toggleStyle(.switch)
                }
            }
        }
    }
}

/// One setting a search found, with its pane; Return or a click goes there.
private struct SearchResultRow: View {
    let row: SettingsSearchRow
    let highlighted: Bool
    let reveal: () -> Void

    var body: some View {
        Button(action: reveal) { label }
            .buttonStyle(.plain)
            .accessibilityLabel(Text(row.title))
            .accessibilityValue(Text(row.pane.title))
            .accessibilityAddTraits(highlighted ? .isSelected : [])
            .listRowBackground(background)
    }

    private var ink: Color { highlighted ? Color(nsColor: .alternateSelectedControlTextColor) : .primary }

    private var label: some View {
        HStack(spacing: 8) {
            SettingsPaneIcon(pane: row.pane)
            VStack(alignment: .leading, spacing: 1) {
                Text(row.title)
                if row.title != row.pane.title {
                    Text(row.pane.title).font(.caption).opacity(0.7)
                }
            }
        }
        .foregroundStyle(ink)
        .padding(.vertical, 2)
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
    }

    @ViewBuilder private var background: some View {
        if highlighted {
            RoundedRectangle(cornerRadius: 6).fill(Color(nsColor: .selectedContentBackgroundColor)).padding(.horizontal, 10)
        }
    }
}
