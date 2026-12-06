import AppKit
import CIbisNative
import SwiftUI

/// The Settings window: a sidebar of panes with search, and each pane a grouped form,
/// all drawn from the engine's declaration. AppKit owns only the window, so the
/// shortcut recorder sees every key and ⌘F reaches the search field.
@MainActor
final class NativeSettingsWindow: NSWindowController, NSWindowDelegate {
    private let model: SettingsModel
    private let shortcuts: OpeningShortcuts
    private let loginItem: LoginItem

    init(engine: EngineClient, shortcuts: OpeningShortcuts, loginItem: LoginItem,
         libraries: LibrarySources? = nil,
         pasteAccess: @escaping () -> Bool = { ibis_native_paste_granted() },
         defaults: PreferenceStore = UserDefaults.standard,
         chooseLibrary: @escaping (NSWindow, URL?) -> Void = { _, _ in },
         reloadLibrary: @escaping () -> Void = {},
         updates: UpdateStatus? = nil,
         openFile: @escaping (URL) -> Void = { NSWorkspace.shared.open($0) },
         applied: @escaping (SettingsResult) -> Void) {
        let libraries = libraries ?? LibrarySources()
        self.shortcuts = shortcuts
        self.loginItem = loginItem
        let model = SettingsModel(engine: engine, libraries: libraries, pasteAccess: pasteAccess,
                                  defaults: defaults, updates: updates, openFile: openFile) { [weak shortcuts] saved in
            shortcuts?.restore(saved.shortcut)
            applied(saved)
        }
        self.model = model
        let window = SettingsHostWindow(shortcuts: shortcuts)
        window.recordPickerKey = { [weak model] event in model?.recordKey(event) ?? false }
        window.isReleasedWhenClosed = false
        super.init(window: window)
        let host = NSHostingController(rootView: SettingsRoot(
            model: model, shortcuts: shortcuts, loginItem: loginItem, libraries: libraries,
            fixLibrary: { [weak self, weak model] fix in
                guard let window = self?.window else { return }
                switch fix {
                case .reloadLibrary:
                    // The engine checks the source again, as the picker's own Reload does.
                    reloadLibrary()
                    model?.read()
                case .locateLibrary: chooseLibrary(window, libraries.missingFile)
                default: chooseLibrary(window, nil)
                }
            }))
        // The pane names the window; the toolbar stays AppKit's, with no sidebar button, as System Settings has.
        host.sceneBridgingOptions = [.title]
        window.contentViewController = host
        window.setContentSize(NSSize(width: 760, height: 540))
        window.find = { [weak model] in model?.searchFocused = true }
        window.arrow = { [weak model] step in model?.moveHighlight(step) ?? false }
        window.delegate = self
    }

    required init?(coder: NSCoder) { nil }

    override func showWindow(_ sender: Any?) {
        if window?.isVisible != true { window?.center() }
        super.showWindow(sender)
        window?.makeKeyAndOrderFront(sender)
        model.refreshPasteAccess()
        loginItem.refresh()
        model.read()
    }

    func windowDidBecomeKey(_ notification: Notification) {
        model.refreshPasteAccess()
        loginItem.refresh()
        model.read()
        if model.pane == .ai { model.aiApps.refresh() }
    }
    func windowDidResignKey(_ notification: Notification) {
        shortcuts.cancelRecording()
        model.cancelKeyRecording()
    }

    func show(_ pane: SettingsPane) {
        model.choose(pane)
        showWindow(nil)
    }

    var pane: SettingsPane { model.pane }

    func loadForReview() -> Bool {
        if !model.busy, model.saved == nil, model.problem != nil { model.read() }
        return reviewTextSize != nil
    }

    var reviewTextSize: Bool? { model.busy ? nil : model.saved.map { $0.preferences.textSize == .larger } }

    var reviewReadFailed: Bool { !model.busy && model.saved == nil && model.problem != nil }

    func useLargerTextForReview() { model.change(.textSize, .string(TextSize.larger.rawValue)) }

    func searchForReview(_ query: String) { model.query = query }

    var reviewMatches: [SettingsMatch] { model.matches }

    var libraryExtensions: [String] { model.saved?.libraryExtensions ?? [] }
    /// Settings saved elsewhere, such as a library chosen or a text size stepped in the picker.
    func didSave(_ saved: SettingsResult) { model.confirmSaved(saved) }
}

@MainActor
private final class SettingsHostWindow: NSWindow {
    private let shortcuts: OpeningShortcuts
    var find: (() -> Void)?
    /// Takes a key for the picker command being recorded; true when it did.
    var recordPickerKey: ((NSEvent) -> Bool)?
    /// Up or down in the search field; true when it moved a result.
    var arrow: ((Int) -> Bool)?

    init(shortcuts: OpeningShortcuts) {
        self.shortcuts = shortcuts
        super.init(contentRect: NSRect(x: 0, y: 0, width: 760, height: 540),
                   styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
                   backing: .buffered, defer: false)
        contentMinSize = NSSize(width: 560, height: 400)
        contentMaxSize = NSSize(width: 1000, height: 1000)
        // Icons only: the default mode keeps a band for item labels above every pane.
        let toolbar = NSToolbar(identifier: "Settings")
        toolbar.displayMode = .iconOnly
        self.toolbar = toolbar
        toolbarStyle = .unified
    }

    override func performKeyEquivalent(with event: NSEvent) -> Bool {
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
        if shortcuts.recordKey(event) || recordPickerKey?(event) == true { return }
        if event.type == .keyDown, event.modifierFlags.intersection([.command, .option, .control, .shift]).isEmpty,
           let step = [125: 1, 126: -1][event.keyCode],
           let editor = firstResponder as? NSTextView, editor.delegate is NSSearchField,
           !editor.hasMarkedText(),
           arrow?(step) == true {
            return
        }
        super.sendEvent(event)
    }
}

/// One jump to a row; asking again for the same row is a new jump.
struct SettingsReveal: Equatable {
    let row: SettingsRowId
    let id = UUID()
}

/// What Settings shows: the saved settings the engine returns, the chosen pane and the search.
@MainActor
final class SettingsModel: ObservableObject {
    @Published private(set) var saved: SettingsResult?
    @Published private(set) var busy = false
    @Published var destination: SettingsDestination?
    @Published var notice: String?
    @Published var screenGranted = false
    @Published var zoteroPresence: ZoteroPresence?
    @Published var previousNightlyZotero: PreviousNightlyZotero?
    @Published var inspector: SettingsInspector?
    @Published private(set) var problem: String?
    @Published private(set) var resetUndo: SettingsUndo?
    private var undoExpiry: Task<Void, Never>?
    /// The settings file, named even when it cannot be read so it can be repaired.
    @Published private(set) var file: SettingsFile?
    @Published private(set) var pasteGranted = false
    @Published var pane: SettingsPane
    @Published var query = "" { didSet { if query != oldValue { search() } } }
    @Published private(set) var matches: [SettingsMatch] = []
    @Published private(set) var searching = false
    @Published private(set) var searchProblem: String?
    private var searchTask: Task<Void, Never>?
    /// The result Return opens: the first match, moved with the arrow keys.
    @Published var highlighted: SettingsRowId?
    @Published var searchFocused = false
    /// The row a search led to: scrolled into view and tinted for a moment.
    @Published var revealed: SettingsReveal?
    private static let paneKey = "SettingsPane"
    /// Counts saves made outside this window, so an older reply here reads again.
    private var savedElsewhere = 0
    let engine: EngineClient
    private lazy var practiceEngine = engine.separateConnection()
    private lazy var searchEngine = engine.separateConnection()
    lazy var aiApps = SettingsAiModel(engine: engine.separateConnection())
    private let libraries: LibrarySources
    private let pasteAccess: () -> Bool
    private let defaults: PreferenceStore
    private let openFile: (URL) -> Void
    private let applied: (SettingsResult) -> Void
    /// The updater, in builds that have one.
    let updates: UpdateStatus?
    var capabilities: SettingsCapabilities { SettingsCapabilities(updates: updates != nil) }

    init(engine: EngineClient, libraries: LibrarySources? = nil,
         pasteAccess: @escaping () -> Bool = { ibis_native_paste_granted() },
         defaults: PreferenceStore = UserDefaults.standard,
         updates: UpdateStatus? = nil,
         openFile: @escaping (URL) -> Void = { NSWorkspace.shared.open($0) },
         applied: @escaping (SettingsResult) -> Void) {
        self.engine = engine
        self.updates = updates
        self.openFile = openFile
        self.libraries = libraries ?? LibrarySources()
        self.pasteAccess = pasteAccess
        self.defaults = defaults
        self.applied = applied
        let remembered = (defaults.dictionary(forKey: Self.paneKey)?["pane"] as? String).flatMap(SettingsPane.init)
        let capabilities = SettingsCapabilities(updates: updates != nil)
        pane = remembered.flatMap { pane in
            pane.page.groups.contains { $0.rows.contains(where: capabilities.supports) } ? pane : nil
        } ?? .general
    }

    private func search() {
        searchTask?.cancel()
        matches = []
        highlighted = nil
        searchProblem = nil
        searching = !query.allSatisfy(\.isWhitespace)
        guard searching else { return }
        searchTask = Task { [weak self, searchEngine, query] in
            do {
                let hits = try await searchEngine.searchSettings(query)
                guard let self, !Task.isCancelled else { return }
                matches = hits.compactMap { SettingsMatch($0, capabilities: self.capabilities) }
                highlighted = matches.first?.id
                searching = false
            } catch {
                guard let self, !Task.isCancelled else { return }
                searchProblem = pickerError(error)
                searching = false
            }
        }
    }

    /// The person picked a pane: it opens next time too.
    func choose(_ pane: SettingsPane) {
        self.pane = pane
        revealed = nil
        destination = nil
        defaults.set(["pane": pane.rawValue], forKey: Self.paneKey)
    }

    /// Up and down arrows in the search field move through the results.
    func moveHighlight(_ step: Int) -> Bool {
        let matches = matches
        guard !matches.isEmpty else { return false }
        let index = matches.firstIndex { $0.id == highlighted } ?? -step
        highlighted = matches[min(max(index + step, 0), matches.count - 1)].id
        return true
    }

    func revealHighlighted() {
        if let match = matches.first(where: { $0.id == highlighted }) ?? matches.first { reveal(match) }
    }

    func reveal(_ match: SettingsMatch) {
        query = ""
        choose(match.pane)
        revealed = SettingsReveal(row: match.row.id)
    }

    func read() { send { [engine] in try await engine.readSettings() } }

    func refreshPasteAccess() {
        pasteGranted = pasteAccess()
        screenGranted = CGPreflightScreenCaptureAccess()
    }

    func practiceCitation(_ query: String) async throws -> String? {
        _ = try await practiceEngine.openPractice(.enUS)
        try Task.checkCancellation()
        return try await practiceEngine.practice(.type(query: query)).preview?.text
    }

    func discoverLibrary() {
        Task {
            guard let found = try? await engine.discoverZotero() else { return }
            zoteroPresence = found.zoteroPresence
            previousNightlyZotero = found.previousNightlyZotero
        }
    }

    func apply(_ request: SettingsChangeRequest) {
        send { [engine] in try await engine.changeSettings(request) }
    }

    func resetPage(_ pane: SettingsPane, shortcuts: OpeningShortcuts, login: LoginItem) {
        if pane == .shortcuts || pane == .general, shortcuts.hasCustomShortcut {
            shortcuts.useDefault()
        }
        if pane == .general {
            if login.status.isOn { login.setEnabled(false) }
            if let updates, !updates.automatic { updates.automatic = true }
        }
        apply(.resetPage(page: pane))
    }

    func backup(_ file: URL, importing: Bool) {
        guard !busy else { return }
        busy = true
        Task {
            defer { busy = false }
            do {
                notice = try await engine.backupSettings(file, importing: importing)
                if importing { useSaved(try await engine.readSettings()) }
            } catch { problem = pickerError(error) }
        }
    }

    func copyDiagnostics(shortcutRegistered: Bool) {
        let facts = Diagnostics.facts(shortcutRegistered: shortcutRegistered, updates: nil)
        Task {
            Diagnostics.copy(await engine.diagnostics(facts))
            notice = PickerWords.text(.diagnosticsCopied)
        }
    }

    func installCLI(in directory: URL) {
        do {
            try FileManager.default.createSymbolicLink(at: directory.appending(path: "ibis"), withDestinationURL: engine.binary)
            notice = SettingsDeclaration.text("settings-tool-installed")
        } catch { problem = SettingsDeclaration.text("settings-install-cli-failed") }
    }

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

    func setEditorEndpoint(_ on: Bool) {
        send { [engine] in try await engine.setEditorEndpoint(on) }
    }

    func setAppDelivery(_ app: String, _ choice: AppPaste?) {
        send(confirming: { $0.appDeliveries.first { $0.app == app }?.choice == choice }) { [engine] in
            try await engine.setAppDelivery(app, choice)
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

    func undoReset() {
        guard let undo = resetUndo, !busy else { return }
        resetUndo = nil
        send { [engine] in try await engine.undoSettingsReset(undo.token) }
    }

    func confirmSaved(_ reply: SettingsResult) {
        savedElsewhere += 1
        useSaved(reply)
    }

    private func useSaved(_ reply: SettingsResult) {
        if let undo = reply.resetUndo {
            resetUndo = undo
            undoExpiry?.cancel()
            undoExpiry = Task { [weak self] in
                try? await Task.sleep(for: .seconds(Int(undo.seconds)))
                guard !Task.isCancelled else { return }
                self?.resetUndo = nil
            }
        }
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
