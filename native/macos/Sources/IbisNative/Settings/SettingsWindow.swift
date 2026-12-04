import AppKit
import CIbisNative
import SwiftUI

@MainActor
final class NativeSettingsWindow: NSWindowController, NSWindowDelegate, NSSearchFieldDelegate {
    private let preferences: NativePreferences
    private let libraries: LibrarySources
    private let shortcuts: OpeningShortcuts
    private let loginItem: LoginItem
    let searchField = NSSearchField()
    private let libraryButton = SettingsLibraryButton()
    private weak var searchOpener: NSResponder?
    private var searchAnnouncement: Task<Void, Never>?

    private let openLibrary: (NSWindow, URL?) -> Void
    /// Speaks to VoiceOver; tests read what would be said.
    private let announce: ((String) -> Void)?

    init(engine: EngineClient, shortcuts: OpeningShortcuts, loginItem: LoginItem,
         libraries: LibrarySources? = nil,
         pasteAccess: @escaping () -> Bool = { ibis_native_paste_granted() },
         keyboardNavigation: @escaping () -> Bool = { NSApp.isFullKeyboardAccessEnabled },
         announce: ((String) -> Void)? = nil,
         chooseLibrary: @escaping (NSWindow, URL?) -> Void = { _, _ in },
         applied: @escaping (SettingsResult) -> Void) {
        let libraries = libraries ?? LibrarySources()
        self.shortcuts = shortcuts
        self.loginItem = loginItem
        self.libraries = libraries
        self.openLibrary = chooseLibrary
        self.announce = announce
        let preferences = NativePreferences(engine: engine, libraries: libraries, pasteAccess: pasteAccess,
                                            keyboardNavigation: keyboardNavigation) { [weak shortcuts] saved in
            shortcuts?.restore(saved.shortcut)
            applied(saved)
        }
        self.preferences = preferences
        let window = SettingsHostWindow(shortcuts: shortcuts)
        window.recordPickerKey = { [weak preferences] event in preferences?.recordKey(event) ?? false }
        window.isReleasedWhenClosed = false
        super.init(window: window)
        // AppKit's own sidebar item, so macOS draws its inset, floating sidebar.
        let sidebar = NSHostingController(rootView: SettingsSidebar(
            preferences: preferences, searchField: searchField,
            select: { [weak self] pane in self?.select(pane) },
            reveal: { [weak self] row in self?.reveal(row) }
        ).modifier(SettingsScale(preferences: preferences)))
        let detail = NSHostingController(rootView: NativeSettingsForm(
            preferences: preferences, shortcuts: shortcuts, loginItem: loginItem,
            libraries: libraries, libraryButton: libraryButton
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
        window.personActed = { [weak preferences] in preferences?.dropFocusRequest() }
        select(.general)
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
        preferences.read()
    }

    func windowDidBecomeKey(_ notification: Notification) {
        preferences.refreshPasteAccess()
        loginItem.refresh()
        preferences.keyWindowRevision += 1
        libraryButton.requestPendingFocus()
    }
    /// The picker key being recorded, if any.
    var recordingKey: PickerActionId? { preferences.recordingKey }

    func cancelKeyRecording() { preferences.cancelKeyRecording() }

    func windowDidResignKey(_ notification: Notification) {
        shortcuts.cancelRecording()
        preferences.cancelKeyRecording()
    }
    func windowDidEndSheet(_ notification: Notification) {
        guard window?.isVisible == true, preferences.pane == .libraries else { return }
        preferences.requestLibraryFocus()
        libraryButton.requestPendingFocus()
    }
    func windowWillClose(_ notification: Notification) {
        select(.general)
    }

    /// Open the pane holding `row` and move keyboard focus to it.
    func show(row: SettingsRowId) {
        if let found = SettingsSearchRow.indexed.first(where: { $0.id == row }) { reveal(found) }
        showWindow(nil)
    }

    var focusedRow: SettingsRowId? { preferences.focused }
    /// The row still waiting for keyboard focus after it was opened.
    var pendingFocus: SettingsRowId? { preferences.focusRequest }

    func show(_ pane: SettingsPane) {
        select(pane)
        showWindow(nil)
    }

    func loadForReview() -> Bool {
        if !preferences.busy, preferences.saved == nil, preferences.problem != nil { preferences.read() }
        return reviewTextSize != nil
    }

    var reviewTextSize: Bool? { preferences.busy ? nil : preferences.saved.map { $0.preferences.textSize == .larger } }

    var reviewReadFailed: Bool {
        !preferences.busy && preferences.saved == nil && preferences.problem != nil
    }

    func useLargerTextForReview() { preferences.change(.textSize, .string(TextSize.larger.rawValue)) }

    var libraryExtensions: [String] { preferences.saved?.libraryExtensions ?? [] }
    func didSave(_ saved: SettingsResult) { preferences.confirmSaved(saved) }

    private func focusRevealedLibraryAction() {
        guard preferences.pane == .libraries, preferences.focusRequest == .library,
              let window, libraryButton.window === window, libraryButton.isEnabled else { return }
        window.makeFirstResponder(libraryButton)
        if window.firstResponder === libraryButton { preferences.libraryActionFocused() }
    }

    @objc private func requestLibraryChoice() {
        guard let window else { return }
        openLibrary(window, libraries.missingFile)
    }

    private func select(_ pane: SettingsPane) {
        shortcuts.cancelRecording()
        clearSearch(endInteraction: true)
        preferences.reveal(nil)
        preferences.pane = pane
        window?.title = pane.title
    }

    /// A control that cannot hold focus leaves it with the search field that found it.
    private func reveal(_ row: SettingsSearchRow) {
        shortcuts.cancelRecording()
        let focus = preferences.reveal(row)
        clearSearch(endInteraction: focus != .unchanged)
        window?.title = row.pane.title
        // The keyboard stays in search, so say where the search led.
        if focus == .unchanged { speak("\(row.title), \(row.pane.title)", from: searchField) }
    }

    private func speak(_ message: String, from element: Any) {
        if let announce { return announce(message) }
        guard NSWorkspace.shared.isVoiceOverEnabled else { return }
        NSAccessibility.post(element: element, notification: .announcementRequested, userInfo: [
            .announcement: message, .priority: NSAccessibilityPriorityLevel.medium.rawValue
        ])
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
        if !sender.stringValue.isEmpty {
            preferences.revealed = nil
            preferences.dropFocusRequest()
        }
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
        speak(message, from: searchField)
    }
}

@MainActor
private final class SettingsHostWindow: NSWindow {
    private let shortcuts: OpeningShortcuts
    var find: (() -> Void)?
    var personActed: (() -> Void)?
    var recordPickerKey: ((NSEvent) -> Bool)?

    init(shortcuts: OpeningShortcuts) {
        self.shortcuts = shortcuts
        super.init(contentRect: NSRect(x: 0, y: 0, width: 720, height: 520),
                   styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
                   backing: .buffered, defer: false)
        contentMinSize = NSSize(width: 640, height: 400)
        titlebarAppearsTransparent = true
        // A toolbar, as System Settings has, so the sidebar floats beside the content.
        // Icons only: the default mode keeps a band for item labels above the first group.
        let toolbar = NSToolbar(identifier: "Settings")
        toolbar.displayMode = .iconOnly
        self.toolbar = toolbar
        toolbarStyle = .unified
    }

    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        personActed?()
        if shortcuts.recordKey(event) || recordPickerKey?(event) == true { return true }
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
        // A click or key is the person acting; a key that reveals a row asks again afterwards.
        if [.leftMouseDown, .rightMouseDown, .keyDown].contains(event.type) { personActed?() }
        if !shortcuts.recordKey(event), recordPickerKey?(event) != true { super.sendEvent(event) }
    }
}

@MainActor
final class NativePreferences: ObservableObject {
    @Published private(set) var saved: SettingsResult?
    @Published private(set) var busy = false
    @Published private(set) var problem: String?
    /// The settings file, named even when it cannot be read so it can be repaired.
    @Published private(set) var file: SettingsFile?
    @Published private(set) var pasteGranted = false
    @Published var pane: SettingsPane = .general
    @Published var search = SettingsSearch()
    /// The row a search led to, scrolled into view once its pane is drawn.
    @Published var revealed: SettingsRowId?
    /// The row a search led to, tinted for a moment.
    @Published var flashed: SettingsRowId?
    /// The row waiting for keyboard focus, kept until focus lands there or the person moves on.
    @Published private(set) var focusRequest: SettingsRowId? {
        didSet { if focusRequest != oldValue { expireFocusRequest() } }
    }
    private var focusRequestExpiry: Task<Void, Never>?
    /// Counts the window becoming key, when a pending request is tried again.
    @Published var keyWindowRevision = 0
    /// The row holding keyboard focus, as SwiftUI last reported it.
    private(set) var focused: SettingsRowId?
    /// Counts saves made outside this window, so an older reply here reads again.
    private var savedElsewhere = 0
    private let engine: EngineClient
    private let libraries: LibrarySources
    private let pasteAccess: () -> Bool
    private let keyboardNavigation: () -> Bool
    private let openFile: (URL) -> Void
    private let applied: (SettingsResult) -> Void

    init(engine: EngineClient, libraries: LibrarySources? = nil,
         pasteAccess: @escaping () -> Bool = { ibis_native_paste_granted() },
         keyboardNavigation: @escaping () -> Bool = { NSApp.isFullKeyboardAccessEnabled },
         openFile: @escaping (URL) -> Void = { NSWorkspace.shared.open($0) },
         applied: @escaping (SettingsResult) -> Void) {
        self.engine = engine
        self.libraries = libraries ?? LibrarySources()
        self.pasteAccess = pasteAccess
        self.keyboardNavigation = keyboardNavigation
        self.openFile = openFile
        self.applied = applied
    }

    /// Opens `row`'s pane, highlights the row and asks for keyboard focus where `SettingsRow.focus` sends it.
    @discardableResult
    func reveal(_ row: SettingsSearchRow?) -> SettingsFocus {
        revealed = row?.id
        guard let row else {
            focusRequest = nil
            return .unchanged
        }
        // The old pane's control goes with its pane, so it no longer holds focus.
        if pane != row.pane { focused = nil }
        pane = row.pane
        let focus = row.row.focus(keyboardNavigation: keyboardNavigation())
        focusRequest = switch focus {
        case .control(let id): id
        case .libraryAction: .library
        case .unchanged: nil
        }
        return focus
    }

    /// SwiftUI reports where focus went; a request ends once its row holds it.
    func focusChanged(to row: SettingsRowId?) {
        focused = row
        if row != nil, row == focusRequest { focusRequest = nil }
    }

    /// A request ends after a while, so a control that is disabled or cannot hold focus never takes it later.
    private func expireFocusRequest() {
        focusRequestExpiry?.cancel()
        guard let row = focusRequest else { return }
        focusRequestExpiry = Task { [weak self] in
            try? await Task.sleep(for: .seconds(5))
            guard !Task.isCancelled, let self, self.focusRequest == row else { return }
            self.focusRequest = nil
        }
    }

    /// The person clicked or pressed a key, so a pending request must not take focus later.
    func dropFocusRequest() { focusRequest = nil }

    /// Asks again for focus on the Library action, as after its sheet closes.
    func requestLibraryFocus() { focusRequest = .library }

    func libraryActionFocused() { if focusRequest == .library { focusRequest = nil } }

    func read() { send { [engine] in try await engine.readSettings() } }

    func refreshPasteAccess() { pasteGranted = pasteAccess() }

    /// Opens the one settings file in the app that edits JSON here.
    func openSettingsFile() {
        Task {
            guard let file = try? await engine.settingsFile() else {
                problem = PickerWords.text(.settingsReadFailed)
                return
            }
            self.file = file
            openFile(URL(fileURLWithPath: file.path))
        }
    }

    /// Puts every setting back; the reply re-registers the opening shortcut.
    func resetAll() { send { [engine] in try await engine.resetSettings() } }

    func openPasteAccess() {
        refreshPasteAccess()
        guard saved?.preferences.paste == true, !pasteGranted else { return }
        PermissionHelper.shared.show { [weak self] in self?.refreshPasteAccess() }
    }

    func change(_ key: SettingsPreference, _ value: PreferenceValue) {
        guard saved != nil else { return }
        send(confirming: { $0.preferences.value(key) == value }) { [engine] in
            try await engine.setPreference(key, value)
        }
    }

    /// The picker command whose new key is being recorded.
    @Published private(set) var recordingKey: PickerActionId?
    /// The command whose key was asked for last, where its refusal shows.
    @Published private(set) var askedKey: PickerActionId?

    func recordKey(for command: PickerActionId) {
        recordingKey = recordingKey == command ? nil : command
    }

    func cancelKeyRecording() { recordingKey = nil }

    /// The pressed key becomes the command's key; Escape alone cancels.
    func recordKey(_ event: NSEvent) -> Bool {
        guard let command = recordingKey, event.type == .keyDown else { return false }
        let flags = event.modifierFlags.intersection([.command, .option, .control, .shift])
        if event.keyCode == 53, flags.isEmpty {
            recordingKey = nil
            return true
        }
        guard let binding = PickerActionKey.binding(for: event) else { return true }
        recordingKey = nil
        setKey(command, binding)
        return true
    }

    func setKey(_ command: PickerActionId, _ binding: String?) {
        guard saved != nil else { return }
        askedKey = command
        send { [engine] in try await engine.setKey(command, binding) }
    }

    /// Settings saved elsewhere, such as a library chosen or a text size stepped in the picker.
    func confirmSaved(_ reply: SettingsResult) {
        savedElsewhere += 1
        useSaved(reply)
    }

    private func useSaved(_ reply: SettingsResult) {
        saved = reply
        file = reply.file
        libraries.read(reply.libraries.first)
        applied(reply)
    }

    private func send(confirming matches: (@Sendable (SettingsResult) -> Bool)? = nil,
                      request: @escaping () async throws -> SettingsResult) {
        guard !busy else { return }
        busy = true
        problem = nil
        let revision = savedElsewhere
        Task {
            defer { busy = false }
            var reply = try? await request()
            if (matches != nil && reply == nil) || revision != savedElsewhere {
                // Resolve a lost reply, or refresh after a library choice or picker save meanwhile.
                let latestRevision = savedElsewhere
                let latest = try? await engine.readSettings()
                guard latestRevision == savedElsewhere else { return }
                // If the write replied, keep the newer library snapshot when refresh fails.
                guard latest != nil || reply == nil else { return }
                reply = latest
            }

            if let reply {
                let confirmed = matches?(reply) ?? true
                useSaved(reply)
                if !confirmed { problem = PickerWords.text(.settingsSaveFailed) }
            } else {
                if revision == savedElsewhere { saved = nil }
                if saved == nil { file = try? await engine.settingsFile() }
                let wording: PickerWord = matches != nil && saved != nil ? .settingsSaveFailed : .settingsReadFailed
                problem = PickerWords.text(wording)
            }
        }
    }
}

private struct SettingsScale: ViewModifier {
    @ObservedObject var preferences: NativePreferences

    func body(content: Content) -> some View {
        let scale: CGFloat = preferences.saved?.preferences.textSize == .larger ? 1.25 : 1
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
                    .foregroundStyle(NativeInk.quietText)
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
    @ObservedObject var libraries: LibrarySources
    @FocusState private var focused: SettingsRowId?
    @AccessibilityFocusState(for: .voiceOver) private var spoken: SettingsRowId?
    @State private var confirmingReset = false
    let libraryButton: SettingsLibraryButton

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
                    preferences.revealed = nil
                    // VoiceOver moves to every revealed row, including a choice the keyboard cannot reach.
                    if target == .library { libraryButton.requestPendingFocus() } else { spoken = target }
                }
                .onChange(of: focused, initial: true) { preferences.focusChanged(to: focused) }
                .task(id: preferences.flashed) {
                    guard preferences.flashed != nil else { return }
                    try? await Task.sleep(for: .seconds(2))
                    if !Task.isCancelled { preferences.flashed = nil }
                }
        }
    }

    private var revealWhenAvailable: SettingsRowId? {
        guard let target = preferences.revealed else { return nil }
        if target == .loginItem { return target }
        guard preferences.saved != nil, !preferences.busy, !shortcuts.saving, !libraries.isReplacing else { return nil }
        return target
    }

    private var settingsForm: some View {
        Form {
            let saved = preferences.saved
            if let problem = preferences.problem {
                Section {
                    if saved == nil {
                        LabeledContent {
                            Button(PickerWords.text(.tryAgain)) { preferences.read() }
                        } label: {
                            Text(problem).foregroundStyle(NativeInk.labelText)
                        }
                    } else {
                        Text(problem).foregroundStyle(NativeInk.labelText)
                    }
                }
            } else if preferences.busy && saved == nil {
                ProgressView().controlSize(.small).frame(maxWidth: .infinity)
            }
            ForEach(preferences.pane.page.groups, id: \.id) { group in
                let rows = group.rows.filter {
                    saved != nil || $0.binding == .native(key: .loginItem) || $0.binding == .action(key: .openSettingsFile)
                }
                if !rows.isEmpty {
                    Section {
                        ForEach(rows, id: \.id) { row in
                            destination(row.id) { setting(row, saved: saved) }
                        }
                    } header: {
                        if let title = group.title {
                            Text(SettingsDeclaration.text(title)).foregroundStyle(NativeInk.labelText)
                        }
                    }
                }
            }
            if let saved, preferences.pane == .appearance {
                Section {
                    AppearancePreview(appearance: saved.preferences.appearance, density: saved.preferences.density)
                        .frame(maxWidth: 420)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 8)
                }
            }
        }
        .formStyle(.grouped)
    }

    /// Every declared binding has one arm here, so a new setting cannot build until the Mac draws it.
    @ViewBuilder private func setting(_ row: SettingsRow, saved: SettingsResult?) -> some View {
        let locked = preferences.busy || shortcuts.saving || libraries.isReplacing
        switch row.binding {
        case .native(.loginItem):
            loginRow(row)
        case .native(.openingShortcut):
            if saved != nil { shortcutRow(row).disabled(locked) }
        case .native(.pasteAccess):
            if let saved { permissionRow(row, saved: saved).disabled(locked) }
        case .native(.updates), .native(.automaticUpdates):
            EmptyView() // Left out of `SettingsDeclaration.shown` until the visible updater draws them.
        case .action(.chooseLibrary):
            if saved != nil { libraryRow(row).disabled(locked) }
        case .action(.allowPaste), .action(.checkForUpdates), .action(.restartToUpdate):
            EmptyView() // Status buttons; no row binds them yet.
        case .action(.openSettingsFile):
            actionRow(row, line: preferences.file?.note, act: preferences.openSettingsFile).disabled(locked)
        case .action(.resetSettings):
            if saved != nil {
                actionRow(row) { confirmingReset = true }
                    .disabled(locked)
                    .confirmationDialog(PickerWords.text(.settingsResetConfirm), isPresented: $confirmingReset) {
                        Button(PickerWords.text(.settingsResetConfirmButton), role: .destructive) { preferences.resetAll() }
                    } message: {
                        Text(SettingsDeclaration.text(row.help))
                    }
            }
        case .pickerKey(let command):
            if let saved { keyRow(row, command, saved: saved).disabled(locked) }
        case .preference(let preference):
            if let saved {
                let confirmed = (preferences.saved ?? saved).preferences
                preferenceRow(row, preference, saved: saved).disabled(locked || !row.isEnabled(confirmed))
            }
        }
    }

    @ViewBuilder private func preferenceRow(_ row: SettingsRow, _ preference: SettingsPreference,
                                            saved: SettingsResult) -> some View {
        let saved = saved.preferences
        switch preference {
        case .appearance, .density, .textSize:
            choice(row, value: saved.value(preference).choice ?? "") { preferences.change(preference, .string($0)) }
        case .paste, .giveBackClipboard, .rowAuthors, .rowYear, .rowVenue:
            preferenceSwitch(row, state: Binding(
                get: { (preferences.saved?.preferences ?? saved).value(preference).isOn },
                set: { preferences.change(preference, .boolean($0)) }
            ))
        }
    }

    private func choice(_ row: SettingsRow, value: String, change: @escaping (String) -> Void) -> some View {
        control(row.id) { SettingsChoice(row: row, value: value, change: change) }
    }

    private func preferenceSwitch(_ row: SettingsRow, state: Binding<Bool>) -> some View {
        control(row.id, switching: state) {
            Text(SettingsDeclaration.text(row.label)).foregroundStyle(NativeInk.labelText)
        }
        .help(SettingsDeclaration.text(row.help))
    }

    @ViewBuilder private func loginRow(_ row: SettingsRow) -> some View {
        control(row.id, switching: Binding(get: { loginItem.status.isOn }, set: loginItem.setEnabled)) {
            VStack(alignment: .leading, spacing: 3) {
                Text(SettingsDeclaration.text(row.label)).foregroundStyle(NativeInk.labelText)
                Text(SettingsDeclaration.text(row.help)).font(.callout).foregroundStyle(NativeInk.quietText)
            }
        }
        .disabled(!loginItem.status.canToggle)
        LoginItemNotice(item: loginItem)
    }

    private func control(_ row: SettingsRowId, @ViewBuilder content: () -> some View) -> some View {
        content().focused($focused, equals: row)
            .accessibilityFocused($spoken, equals: row)
            .settingsFocusRequest(row, preferences: preferences) { focused = $0 }
            .accessibilityIdentifier("ibis.settings.\(row.rawValue)")
    }

    private func control<Label: View>(
        _ row: SettingsRowId, switching state: Binding<Bool>,
        @ViewBuilder label: () -> Label
    ) -> some View {
        control(row) {
            Toggle(isOn: state, label: label)
                .toggleStyle(.switch)
                .settingsKeyboardFocus { state.wrappedValue.toggle() }
        }
    }

    private func destination(_ row: SettingsRowId, @ViewBuilder content: () -> some View) -> some View {
        content().id(row)
            .listRowBackground(row == preferences.flashed ? Color.accentColor.opacity(0.14) : nil)
    }

    @ViewBuilder private func libraryRow(_ row: SettingsRow) -> some View {
        let action: PickerWord = if libraries.missingFile != nil {
            .findSource
        } else if libraries.saved != nil {
            .settingsReplaceLibrary
        } else {
            .choose
        }
        HStack(alignment: .top, spacing: 12) {
            SettingsLibrarySources(libraries: libraries)
            SettingsLibraryButtonHost(button: libraryButton, title: PickerWords.text(action))
                .fixedSize()
        }
        .help(SettingsDeclaration.text(row.help))
        if libraries.isReplacing { ProgressView().controlSize(.small) }
    }

    private func shortcutRow(_ row: SettingsRow) -> some View {
        let title = SettingsDeclaration.text(row.label)
        return LabeledContent {
            HStack(spacing: 8) {
                if shortcuts.hasCustomShortcut {
                    Button(PickerWords.text(.restoreShortcut)) { shortcuts.useDefault() }
                        .buttonStyle(.link)
                }
                let label = shortcuts.active?.label ?? PickerWords.text(.shortcutNotAssigned)
                control(row.id) {
                    Button { shortcuts.beginRecording() } label: {
                        Text(shortcuts.recording ? PickerWords.text(.recordShortcut) : label)
                            .monospaced(!shortcuts.recording && shortcuts.active != nil)
                            .frame(minWidth: 96)
                    }
                    .settingsKeyboardFocus(activate: shortcuts.beginRecording)
                    .accessibilityLabel(Text(title))
                    .accessibilityValue(Text(shortcuts.recording ? PickerWords.text(.recordShortcut) : label))
                }
            }
        } label: {
            Text(title).foregroundStyle(NativeInk.labelText)
            if let issue = shortcuts.issue {
                Text(PickerWords.text(issue)).foregroundStyle(NativeInk.quietText)
            }
        }
        .help(SettingsDeclaration.text(row.help))
    }

    /// A picker command's key: press the button and type the new key, or reset it.
    /// A row whose one button acts; `line` replaces the help line when the engine has news.
    private func actionRow(_ row: SettingsRow, line: String? = nil, act: @escaping () -> Void) -> some View {
        let button = if case let .action(button) = row.control { button } else { row.label }
        return LabeledContent {
            control(row.id) {
                Button(SettingsDeclaration.text(button), action: act).settingsKeyboardFocus(activate: act)
            }
        } label: {
            Text(SettingsDeclaration.text(row.label)).foregroundStyle(NativeInk.labelText)
            Text(line ?? SettingsDeclaration.text(row.helpLine)).font(.callout).foregroundStyle(NativeInk.quietText)
        }
        .help(SettingsDeclaration.text(row.help))
    }

    private func keyRow(_ row: SettingsRow, _ command: PickerActionId, saved: SettingsResult) -> some View {
        let title = SettingsDeclaration.text(row.label)
        let key = saved.keys.first { $0.command == command }
        let recording = preferences.recordingKey == command
        let shown = key?.keys.first.flatMap { PickerActionKey($0)?.glyph } ?? PickerWords.text(.shortcutNotAssigned)
        return LabeledContent {
            HStack(spacing: 8) {
                if key?.custom == true {
                    Button(PickerWords.text(.restoreShortcut)) { preferences.setKey(command, nil) }
                }
                control(row.id) {
                    Button { preferences.recordKey(for: command) } label: {
                        Text(recording ? PickerWords.text(.recordShortcut) : shown)
                            .monospaced(!recording)
                            .frame(minWidth: 96)
                    }
                    .settingsKeyboardFocus { preferences.recordKey(for: command) }
                    .accessibilityLabel(Text(title))
                    .accessibilityValue(Text(recording ? PickerWords.text(.recordShortcut) : shown))
                }
            }
        } label: {
            Text(title).foregroundStyle(NativeInk.labelText)
            if preferences.askedKey == command, let refusal = saved.keyRefusal {
                Text(refusal).foregroundStyle(NativeInk.quietText)
            } else {
                Text(SettingsDeclaration.text(row.helpLine)).font(.callout).foregroundStyle(NativeInk.quietText)
            }
        }
        .help(SettingsDeclaration.text(row.help))
    }

    private func permissionRow(_ row: SettingsRow, saved: SettingsResult) -> some View {
        let needsAccess = saved.preferences.paste && !preferences.pasteGranted
        let wording: PickerWord = if !saved.preferences.paste {
            .copyMode
        } else if needsAccess {
            .settingsPasteAccessNeeded
        } else {
            .settingsPasteReady
        }
        let status = VStack(alignment: .leading, spacing: 8) {
            Text(SettingsDeclaration.text(row.label)).foregroundStyle(NativeInk.labelText)
            Text(PickerWords.text(wording)).font(.callout).foregroundStyle(NativeInk.quietText)
        }
        return VStack(alignment: .leading, spacing: 8) {
            if needsAccess {
                status
                Text(PickerWords.text(.pasteNeedsAccess)).foregroundStyle(NativeInk.quietText)
                Text(PickerWords.text(.pasteTryAgain)).foregroundStyle(NativeInk.quietText)
                control(row.id) {
                    Button(PickerWords.text(.openSystemSettings)) { preferences.openPasteAccess() }
                        .settingsKeyboardFocus(activate: preferences.openPasteAccess)
                }
            } else {
                control(row.id) {
                    status.accessibilityElement(children: .combine).focusable()
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .help(SettingsDeclaration.text(row.help))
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

    private var ink: Color { highlighted ? Color(nsColor: .alternateSelectedControlTextColor) : NativeInk.labelText }

    private var label: some View {
        HStack(spacing: 8) {
            SettingsPaneIcon(pane: row.pane)
            VStack(alignment: .leading, spacing: 1) {
                Text(row.title)
                if row.title != row.pane.title {
                    Text(row.pane.title).font(.caption)
                        .foregroundStyle(highlighted ? ink : NativeInk.quietText)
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

extension SettingsRow {
    /// A row the declaration dims until another switch is on.
    func isEnabled(_ preferences: SettingsPreferences) -> Bool {
        switch enabledWhen {
        case nil: true
        case .on(let key): preferences.value(key).isOn
        }
    }
}
