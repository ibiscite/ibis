import UniformTypeIdentifiers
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
         applied: @escaping (SettingsResult, Bool) -> Void) {
        let libraries = libraries ?? LibrarySources()
        self.shortcuts = shortcuts
        self.loginItem = loginItem
        let model = SettingsModel(engine: engine, libraries: libraries, pasteAccess: pasteAccess,
                                  defaults: defaults, updates: updates) { [weak shortcuts] saved, resetText in
            shortcuts?.restore(saved.shortcut)
            applied(saved, resetText)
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
        window.setContentSize(NSSize(width: 720, height: 520))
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
    }
    func windowDidResignKey(_ notification: Notification) {
        shortcuts.cancelRecording()
        model.cancelKeyRecording()
    }

    func show(_ pane: SettingsPane) {
        model.pane = pane
        showWindow(nil)
    }

    var pane: SettingsPane { model.pane }

    func loadForReview() -> Bool {
        if !model.busy, model.saved == nil, model.problem != nil { model.read() }
        return reviewTextSize != nil
    }

    var reviewTextSize: Bool? { model.busy ? nil : model.saved?.preferences.largerText }

    var reviewReadFailed: Bool { !model.busy && model.saved == nil && model.problem != nil }

    func useLargerTextForReview() { model.change(.largerText, .boolean(true)) }

    func searchForReview(_ query: String) { model.query = query }

    var reviewMatches: [SettingsMatch] { model.matches }

    var libraryExtensions: [String] { model.saved?.libraryExtensions ?? [] }
    func didSelectLibrary(_ saved: SettingsResult) { model.confirmLibrary(saved) }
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
        super.init(contentRect: NSRect(x: 0, y: 0, width: 720, height: 520),
                   styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
                   backing: .buffered, defer: false)
        contentMinSize = NSSize(width: 640, height: 420)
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
    @Published private(set) var problem: String?
    @Published private(set) var pasteGranted = false
    @Published var pane: SettingsPane
    @Published var query = "" { didSet { if query != oldValue { highlighted = matches.first?.id } } }
    /// The result Return opens: the first match, moved with the arrow keys.
    @Published var highlighted: SettingsRowId?
    @Published var searchFocused = false
    /// The row a search led to: scrolled into view and tinted for a moment.
    @Published var revealed: SettingsReveal?
    private static let paneKey = "SettingsPane"
    private var libraryRevision = 0
    private let engine: EngineClient
    private let libraries: LibrarySources
    private let pasteAccess: () -> Bool
    private let defaults: PreferenceStore
    private let applied: (SettingsResult, Bool) -> Void
    /// The updater, in builds that have one.
    let updates: UpdateStatus?
    var capabilities: SettingsCapabilities { SettingsCapabilities(updates: updates != nil) }

    init(engine: EngineClient, libraries: LibrarySources? = nil,
         pasteAccess: @escaping () -> Bool = { ibis_native_paste_granted() },
         defaults: PreferenceStore = UserDefaults.standard,
         updates: UpdateStatus? = nil,
         applied: @escaping (SettingsResult, Bool) -> Void) {
        self.engine = engine
        self.updates = updates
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

    /// The rows a search finds, in the order the panes show them.
    var matches: [SettingsMatch] { SettingsMatch.search(query, in: capabilities) }

    /// The person picked a pane: it opens next time too.
    func choose(_ pane: SettingsPane) {
        self.pane = pane
        revealed = nil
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

    func refreshPasteAccess() { pasteGranted = pasteAccess() }

    func openPasteAccess() {
        refreshPasteAccess()
        guard saved?.preferences.paste == true, !pasteGranted else { return }
        PermissionHelper.shared.show { [weak self] in self?.refreshPasteAccess() }
    }

    func change(_ key: SettingsPreference, _ value: PreferenceValue) {
        guard saved != nil else { return }
        send(resettingText: key == .largerText, confirming: { $0.preferences.value(key) == value }) { [engine] in
            try await engine.setPreference(key, value)
        }
    }

    func setCopyOnly(_ app: String, _ copyOnly: Bool) {
        let app = app.lowercased()
        send(confirming: { $0.copyOnlyApps.contains(app) == copyOnly }) { [engine] in
            try await engine.setCopyOnly(app, copyOnly)
        }
    }

    func chooseCopyOnlyApp() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.applicationBundle]
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        panel.directoryURL = FileManager.default.urls(for: .applicationDirectory, in: .localDomainMask).first
        let selected: (NSApplication.ModalResponse) -> Void = { [weak self] response in
            guard response == .OK, let url = panel.url, let id = Bundle(url: url)?.bundleIdentifier else { return }
            self?.setCopyOnly(id, true)
        }
        if let window = NSApp.keyWindow {
            panel.beginSheetModal(for: window, completionHandler: selected)
        } else {
            panel.begin(completionHandler: selected)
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

    func confirmLibrary(_ reply: SettingsResult) {
        libraryRevision += 1
        useSaved(reply, resetText: false)
    }

    private func useSaved(_ reply: SettingsResult, resetText: Bool) {
        saved = reply
        libraries.read(reply.libraries.first)
        applied(reply, resetText)
    }

    private func send(resettingText: Bool = false, confirming matches: (@Sendable (SettingsResult) -> Bool)? = nil,
                      request: @escaping () async throws -> SettingsResult) {
        guard !busy else { return }
        busy = true
        problem = nil
        let revision = libraryRevision
        Task {
            defer { busy = false }
            var reply = try? await request()
            if matches != nil, reply == nil || revision != libraryRevision {
                // Resolve a lost reply or refresh after a concurrent library choice.
                let latestRevision = libraryRevision
                let latest = try? await engine.readSettings()
                guard latestRevision == libraryRevision else { return }
                // If the write replied, keep the newer library snapshot when refresh fails.
                guard latest != nil || reply == nil else { return }
                reply = latest
            } else {
                guard revision == libraryRevision else { return }
            }

            if let reply {
                let confirmed = matches?(reply) ?? true
                useSaved(reply, resetText: resettingText && confirmed)
                if !confirmed { problem = PickerWords.text(.settingsSaveFailed) }
            } else {
                if revision == libraryRevision { saved = nil }
                let wording: PickerWord = matches != nil && saved != nil ? .settingsSaveFailed : .settingsReadFailed
                problem = PickerWords.text(wording)
            }
        }
    }
}
