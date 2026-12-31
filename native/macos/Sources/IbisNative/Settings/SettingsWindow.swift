import AppKit
import CIbisNative
import SwiftUI
import UniformTypeIdentifiers

/// The Settings window: a sidebar of panes with search, and each pane a grouped form,
/// all drawn from the engine's declaration. The window routes the shortcut
/// recorder and the keys for the native sidebar search field.
@MainActor
final class NativeSettingsWindow: NSWindowController, NSWindowDelegate {
    private let model: SettingsModel
    private let shortcuts: OpeningShortcuts
    private let loginItem: LoginItem
    private var closing = false

    init(engine: EngineClient, shortcuts: OpeningShortcuts, loginItem: LoginItem,
         libraries: LibrarySources? = nil,
         pasteAccess: @escaping () -> Bool = { ibis_native_full_paste_granted() },
         reloadLibrary: @escaping () -> Void = {},
         chooseLibrary: @escaping (NSWindow) -> Void = { _ in },
         aiAdditions: AiAdditions? = nil,
         updates: UpdateStatus? = nil,
         updateFacts: @escaping () -> UpdateFacts? = { nil },
         openFile: @escaping (URL) -> Void = { NSWorkspace.shared.open($0) },
         applied: @escaping (SettingsResult) -> Void) {
        let libraries = libraries ?? LibrarySources()
        self.shortcuts = shortcuts
        self.loginItem = loginItem
        let model = SettingsModel(engine: engine.separateConnection(), libraries: libraries, pasteAccess: pasteAccess,
                                  updates: updates, updateFacts: updateFacts, openFile: openFile) { [weak shortcuts] saved in
            shortcuts?.restore(saved.shortcut, firstRun: saved.firstRun, keys: saved.keys)
            applied(saved)
        }
        self.model = model
        let window = SettingsHostWindow(shortcuts: shortcuts)
        model.hostWindow = window
        model.shortcutRegistered = { [weak shortcuts] in shortcuts?.active != nil && shortcuts?.registrationIssue == nil }
        model.reloadLibrary = reloadLibrary
        model.chooseLibrary = { [weak window] in if let window { chooseLibrary(window) } }
        window.recordPickerKey = { [weak model] event in model?.recordKey(event) ?? false }
        window.isReleasedWhenClosed = false
        super.init(window: window)
        let host = NSHostingController(rootView: SettingsRoot(
            model: model, shortcuts: shortcuts, loginItem: loginItem, libraries: libraries, aiAdditions: aiAdditions))
        host.sceneBridgingOptions = [.title, .toolbars]
        window.contentViewController = host
        window.setContentSize(NSSize(width: CGFloat(LayoutTokens.settingsWidth),
                                          height: CGFloat(LayoutTokens.settingsHeight)))
        window.find = { [weak model] in model?.searchFocused = true }
        window.arrow = { [weak model] step in model?.moveHighlight(step) ?? false }
        window.acceptSearch = { [weak model] in model?.revealHighlighted() ?? false }
        window.delegate = self
    }

    required init?(coder: NSCoder) { nil }

    var hasDrafts: Bool { !model.drafts.isEmpty }

    func finishEditing() async -> Bool {
        guard hasDrafts else { return true }
        guard window?.makeFirstResponder(nil) != false else { return false }
        if await model.finishEditing() { return true }
        window?.makeKeyAndOrderFront(nil)
        return false
    }

    func windowShouldClose(_ sender: NSWindow) -> Bool {
        guard hasDrafts else { return true }
        guard !closing else { return false }
        closing = true
        Task {
            defer { closing = false }
            if await finishEditing() { sender.close() }
        }
        return false
    }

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
        model.readZoteroAnswer()
    }
    func windowDidResignKey(_ notification: Notification) {
        model.acceptWhenReady = false
        shortcuts.cancelRecording()
        model.cancelKeyRecording()
    }

    func show(_ pane: SettingsPane) {
        model.choose(pane)
        showWindow(nil)
    }

    /// One page's detail, opened from outside Settings, with Back to the page.
    func show(_ pane: SettingsPane, detail: SettingsDetailTarget) {
        model.choose(pane, detail: detail)
        showWindow(nil)
    }

    var pane: SettingsPane { model.pane }
    var pageTitle: String? { model.screen?.pages.first { $0.id == pane }?.title }

    func loadForReview() -> Bool {
        if !model.busy, model.saved == nil, model.problem != nil { model.read() }
        return reviewTextSize != nil
    }

    var reviewTextSize: Bool? { model.busy ? nil : model.saved.map { $0.preferences.textSize == .larger } }

    var reviewReadFailed: Bool { !model.busy && model.saved == nil && model.problem != nil }

    func useLargerTextForReview() { model.change(.textSize, .string(TextSize.larger.rawValue)) }

    func searchForReview(_ query: String) { model.query = query }

    func revealForReview(_ row: SettingsRowId) {
        guard let match = model.matches.first(where: { $0.id == row }) else { return }
        model.reveal(match)
    }

    func recordShortcutForReview(_ event: NSEvent) -> Bool {
        shortcuts.beginRecording()
        window?.sendEvent(event)
        return shortcuts.issue == .shortcutInUse
    }

    func showAboutLinksForReview() { model.choose(.about, detail: .aboutLinks) }

    var reviewMatches: [SettingsMatch] { model.matches }
    var reviewSidebar: [ReviewAnchor: CGRect] { model.reviewSidebar }

    var libraryExtensions: [String] { model.saved?.libraryExtensions ?? [] }
    /// Settings saved elsewhere, such as a library chosen or a text size stepped in the picker.
    func didSave(_ saved: SettingsResult) { model.confirmSaved(saved) }
    func settingsChanged(_ saved: SettingsResult) { model.settingsChanged(saved) }
}

@MainActor
private final class SettingsHostWindow: NSWindow {
    private let shortcuts: OpeningShortcuts
    var find: (() -> Void)?
    /// Takes a key for the picker command being recorded; true when it did.
    var recordPickerKey: ((NSEvent) -> Bool)?
    /// Up or down in the search field; true when it moved a result.
    var arrow: ((Int) -> Bool)?
    var acceptSearch: (() -> Bool)?

    init(shortcuts: OpeningShortcuts) {
        self.shortcuts = shortcuts
        super.init(contentRect: NSRect(x: 0, y: 0, width: CGFloat(LayoutTokens.settingsWidth),
                                          height: CGFloat(LayoutTokens.settingsHeight)),
                   styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
                   backing: .buffered, defer: false)
        contentMinSize = NSSize(width: CGFloat(LayoutTokens.settingsMinWidth), height: CGFloat(LayoutTokens.settingsMinHeight))
        contentMaxSize = NSSize(width: 1000, height: 1000)
        toolbarStyle = .unified
    }

    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if shortcuts.recordKey(event) || recordPickerKey?(event) == true { return true }
        // The reset receipt also offers Command-Z. Never spend it on a text edit.
        if event.modifierFlags.intersection([.command, .option, .control, .shift]) == [.command],
           event.shortcutCharacter?.lowercased() == "z", let editor = firstResponder as? NSTextView,
           let undo = editor.undoManager, undo.canUndo {
            undo.undo()
            return true
        }
        if event.modifierFlags.intersection([.command, .option, .control, .shift]) == [.command],
           event.shortcutCharacter?.lowercased() == "f",
           (firstResponder as? NSTextInputClient)?.hasMarkedText() != true {
            find?()
            return true
        }
        return routeSearchKey(event) || super.performKeyEquivalent(with: event)
    }

    override func sendEvent(_ event: NSEvent) {
        if event.type == .leftMouseDown || event.type == .rightMouseDown { shortcuts.cancelRecording() }
        if shortcuts.recordKey(event) || recordPickerKey?(event) == true { return }
        if !routeSearchKey(event) { super.sendEvent(event) }
    }

    /// The field editor owns text input. The window pairs the result moved by
    /// its arrow keys with Return, before the field editor can submit the query.
    private func routeSearchKey(_ event: NSEvent) -> Bool {
        guard event.type == .keyDown,
              event.modifierFlags.intersection([.command, .option, .control, .shift]).isEmpty,
              let editor = firstResponder as? NSTextView, !editor.hasMarkedText(),
              let field = editor.delegate as? NSSearchField,
              !NativeTextField.ownsSearchField(field) else { return false }
        switch event.specialKey {
        case .upArrow: return arrow?(-1) == true
        case .downArrow: return arrow?(1) == true
        case .carriageReturn, .enter: return acceptSearch?() == true
        default: return false
        }
    }
}

@MainActor
final class SettingsModel: ObservableObject {
    weak var hostWindow: NSWindow?
    var reviewSidebar: [ReviewAnchor: CGRect] = [:]
    @Published private(set) var saved: SettingsResult?
    @Published private(set) var screen: SettingsScreen?
    var pane: SettingsPane { screen?.open ?? .general }
    @Published private(set) var busy = false
    private var tail: Task<Void, Never>?
    private var queued = 0
    private var askedZotero = false
    // Only plain fields that save on blur. A rejected edit outlives the pane that showed it.
    private(set) var drafts: [String: String] = [:]
    @Published private(set) var draftErrors: [String: String] = [:]
    private var editing: String?
    private var draftTargets: [String: (page: SettingsPane, row: SettingsRowId?)] = [:]
    private var sending: [String: (text: String, request: UUID)] = [:]
    var shortcutRegistered = { false }
    var reloadLibrary: () -> Void = {}
    @Published var notice: String?
    @Published var screenGranted = false
    @Published var zoteroPresence: ZoteroPresence?
    @Published var previousNightlyZotero: PreviousNightlyZotero?
    /// Libraries other reference managers have open, from the last discovery read.
    @Published private(set) var foundLibraries: [FoundLibrary] = []
    /// The ways to choose a library, from the same read.
    @Published private(set) var librarySources: [SettingsLibrarySource] = []
    @Published private(set) var libraryManager: SettingsManagerLine?
    @Published private(set) var problem: String?
    @Published private(set) var resetUndo: SettingsUndo?
    private var restoreNativeReset: (() -> Void)?
    private var undoExpiry: Task<Void, Never>?
    /// Opens the picker's Choose Library sheet over this window.
    var chooseLibrary: () -> Void = {}
    /// The settings file, named even when it cannot be read so it can be repaired.
    @Published private(set) var file: SettingsFile?
    @Published private(set) var pasteGranted = false
    @Published private(set) var pasteLimited = false
    @Published var query = "" { didSet { if query != oldValue { search() } } }
    @Published var matchGroups: [(root: SettingsPane, matches: [SettingsMatch])] = []
    var matches: [SettingsMatch] { matchGroups.flatMap(\.matches) }
    var acceptWhenReady = false
    @Published var searching = false
    @Published var searchProblem: String?
    var searchTask: Task<Void, Never>?
    /// The result Return opens: the first match, moved with the arrow keys.
    @Published var highlighted: SettingsRowId?
    @Published var searchFocused = false
    /// The row a search led to: scrolled into view and tinted for a moment.
    @Published var revealed: SettingsReveal?
    private var detailOrigin: SettingsRowId?
    let engine: EngineClient
    private let libraries: LibrarySources
    private let pasteAccess: () -> Bool
    private let openFile: (URL) -> Void
    private let applied: (SettingsResult) -> Void
    /// The updater, in builds that have one.
    let updates: UpdateStatus?
    private let updateFacts: () -> UpdateFacts?
    var capabilities: SettingsCapabilities { SettingsCapabilities(updates: updates != nil) }

    init(engine: EngineClient, libraries: LibrarySources? = nil,
         pasteAccess: @escaping () -> Bool = { ibis_native_full_paste_granted() },
         updates: UpdateStatus? = nil,
         updateFacts: @escaping () -> UpdateFacts? = { nil },
         openFile: @escaping (URL) -> Void = { NSWorkspace.shared.open($0) },
         applied: @escaping (SettingsResult) -> Void) {
        self.engine = engine
        self.updates = updates
        self.updateFacts = updateFacts
        self.openFile = openFile
        self.libraries = libraries ?? LibrarySources()
        self.pasteAccess = pasteAccess
        self.applied = applied
    }

    // Keep each act, its local effect and Finished together on this window's connection.
    private func enqueue(_ operation: @escaping @MainActor () async throws -> Void) {
        queued += 1
        busy = true
        tail = Task { [tail] in
            await tail?.value
            defer {
                queued -= 1
                if queued == 0 { busy = false; self.tail = nil }
            }
            do { try await operation() }
            catch let error as EngineClient.Rejected { problem = error.data.text }
            catch is SettingsSaveFailed { problem = PickerWords.text(.settingsSaveFailed) }
            catch { problem = pickerError(error) }
        }
    }

    func choose(_ page: SettingsPane, detail: SettingsDetailTarget? = nil, reveal: SettingsRowId? = nil) {
        notice = nil
        problem = nil
        turn(.show(detail: detail, page: page), reveal: reveal)
    }

    func read() {
        guard !busy else { return }
        refreshPasteAccess()
        if hostWindow != nil || screen != nil {
            turn(screen == nil ? .show(detail: nil, page: .general) : .refresh)
        } else {
            // Welcome needs the saved settings without opening a Settings page.
            enqueue { [self] in
                do {
                    let reply = try await engine.readSettings()
                    if saved == nil { problem = nil }
                    useSaved(reply)
                }
                catch { await readFailed() }
            }
        }
    }

    private func readFailed() async {
        saved = nil
        file = try? await engine.settingsFile()
        problem = PickerWords.text(.settingsReadFailed)
    }

    private func ask(_ input: SettingsAct) async throws -> SettingsResult {
        // An act can spend a press. A reconnect must never replay it.
        let result = try await engine.sendChange(SettingsReadMethod.self, .act(input: input))
        guard result.screen != nil else { throw LinkError.invalidFrame }
        return result
    }

    func editField(_ id: String, text: String, saved: String) {
        if draftErrors[id] != nil { draftErrors[id] = nil }
        // Typing the old value while a write is pending is another edit.
        drafts[id] = text == saved && sending[id] == nil ? nil : text
        if drafts[id] == nil { draftTargets[id] = nil }
        else if draftTargets[id] == nil {
            draftTargets[id] = (pane, screen?.body.flatMap(\.rows).first { $0.id == id }?.origin)
        }
        editing = drafts[id] == nil ? nil : id
    }

    func finishEditing() async -> Bool {
        if let editing { submitDraft(editing) }
        while !sending.isEmpty, let tail { await tail.value }
        guard let id = drafts.keys.first else { return true }
        if editing == nil, let target = draftTargets[id] {
            if target.page != pane || screen?.detail != nil { choose(target.page, reveal: target.row) }
            else if let row = target.row { revealed = SettingsReveal(row: row) }
        }
        return false
    }

    func cancelDraft(_ id: String) {
        guard sending[id] == nil else { return }
        drafts[id] = nil
        draftTargets[id] = nil
        draftErrors[id] = nil
    }

    func submitDraft(_ id: String) {
        if editing == id { editing = nil }
        guard let text = drafts[id], sending[id]?.text != text else { return }
        let request = UUID()
        sending[id] = (text, request)
        turn(.enter(id: id, text: text), completed: { [self] success in
            guard sending[id]?.request == request else { return }
            sending[id] = nil
            guard drafts[id] == text else { return }
            draftErrors[id] = success ? nil : (problem ?? PickerWords.text(.settingsSaveFailed))
            guard success else { return }
            drafts[id] = nil
            draftTargets[id] = nil
        })
    }

    func turn(_ input: SettingsAct, reveal: SettingsRowId? = nil,
              secret: (() -> String?)? = nil, completed: ((Bool) -> Void)? = nil) {
        // Saving redraws the screen. Only a still-identical detail link may
        // follow that redraw. All other presses keep their original number.
        let navigation: SettingsLine?
        if case let .press(id, number) = input, let screen, screen.number == number, screen.detail == nil {
            navigation = screen.body.flatMap(\.rows).first { row in
                guard row.link, !row.destructive, !row.disabled, row.selected == nil,
                      case let .button(button, _, _) = row.parts.first else { return false }
                return button == id
            }
        } else { navigation = nil }
        let followsSave = editing != nil || !sending.isEmpty
        let source = pane
        if let editing {
            if case .show = input { submitDraft(editing) }
            else if navigation != nil { submitDraft(editing) }
        }
        enqueue { [self] in
            var success = false
            defer { completed?(success) }
            if input != .refresh { problem = nil; notice = nil }
            var reply: SettingsResult
            var action = input
            if followsSave, let navigation, case let .press(id, _) = input, let screen,
               screen.open == source, screen.detail == nil, screen.body.flatMap(\.rows).contains(navigation) {
                action = .press(id: id, screen: screen.number)
            }
            do { reply = try await ask(action) }
            catch {
                // A failed outside refresh must leave the current editor mounted.
                if screen == nil, (try? await engine.readSettings()) == nil {
                    await readFailed()
                    return
                }
                throw error
            }
            if let pending = reply.screen, let effect = pending.effect {
                var chosen: String?
                do { success = try await perform(effect, secret: secret, chosen: &chosen) }
                catch is SettingsSaveFailed { problem = PickerWords.text(.settingsSaveFailed) }
                catch { problem = pickerError(error) }
                reply = try await ask(.finished(chosen: chosen, screen: pending.number, success: success))
            } else { success = true }
            // Back and choosing a format both return to the row that opened the detail.
            if case .show = input {
                detailOrigin = nil
                revealed = reveal.map { SettingsReveal(row: $0, fromSearch: true) }
            } else if let previous = screen, let next = reply.screen, next.open == previous.open {
                if !previous.back, next.back {
                    detailOrigin = navigation?.origin
                    revealed = nil
                } else if previous.back, !next.back {
                    revealed = detailOrigin.map { SettingsReveal(row: $0) }
                    detailOrigin = nil
                }
            }
            screen = reply.screen
            useSaved(reply, notifying: false)
            if case .show = input, pane == .libraries { discoverLibrary() }
        }
    }

    private func perform(_ effect: SettingsDetailAction, secret: (() -> String?)?, chosen: inout String?) async throws -> Bool {
        switch effect {
        case let .change(request, _):
            if let secret {
                guard case let .enter(entry, nil) = request, let text = secret() else { return false }
                try await save(.enter(entry: entry, text: text))
            } else {
                if request == .askZotero { askedZotero = true }
                try await save(request)
            }
        case let .agent(request):
            notice = try await engine.changeAiSettings(request).outcome
        case let .command(row, _):
            guard case let .action(key) = SettingsDeclaration.rows[row]?.binding else { return false }
            switch key {
            case .openSettingsFile: try await openFileForEditing()
            case .copyDiagnostics: return await copyDiagnostics()
            case .resetSettings:
                guard let hostWindow else { return false }
                let alert = NSAlert()
                alert.messageText = PickerWords.text(.resetConfirm)
                alert.informativeText = PickerWords.text(.resetConfirmLine)
                alert.addButton(withTitle: PickerWords.text(.resetConfirmButton)).hasDestructiveAction = true
                alert.addButton(withTitle: PickerWords.text(.cancel))
                guard await alert.beginSheetModal(for: hostWindow) == .alertFirstButtonReturn else { return false }
                try await save(.resetAll)
            case .repairIbis: try await maintenancePlan(.repair)
            case .removeIbis: try await maintenancePlan(.uninstall)
            case .reloadLibrary: reloadLibrary()
            case .openLanguageSettings: openLanguageSettings()
            }
        case let .copy(text):
            guard Diagnostics.copy(text) else { throw LinkError.changed }
            notice = PickerWords.text(.copied)
        case .copyDiagnostics: return await copyDiagnostics()
        case let .reveal(path):
            let url = URL(fileURLWithPath: path)
            if url.hasDirectoryPath { return NSWorkspace.shared.open(url) }
            NSWorkspace.shared.activateFileViewerSelecting([url])
        case let .openLink(address):
            guard let url = URL(string: address) else { return false }
            return NSWorkspace.shared.open(url)
        case let .pickFile(picker): return try await pickFile(picker, chosen: &chosen)
        case .installUserPath, .navigate, .page, .refresh: return false
        }
        return true
    }

    func openLanguageSettings() {
        if let url = URL(string: "x-apple.systempreferences:com.apple.Localization-Settings.extension"),
           NSWorkspace.shared.open(url) { return }
        NSWorkspace.shared.open(URL(fileURLWithPath: "/System/Applications/System Settings.app"))
    }

    func refreshPasteAccess() {
        pasteGranted = pasteAccess()
        pasteLimited = !pasteGranted && ibis_native_paste_granted()
        screenGranted = CGPreflightScreenCaptureAccess()
    }

    func discoverLibrary(includeFoundFiles: Bool = true) {
        Task {
            guard let found = try? await engine.discoverZotero() else { return }
            librarySources = found.librarySources?.sources ?? []
            libraryManager = found.librarySources?.manager
            if screen != nil { turn(.refresh) }
            // Pictures never show what is on this Mac.
            guard includeFoundFiles, ReviewState.requested == nil else { return }
            zoteroPresence = found.zoteroPresence
            previousNightlyZotero = found.previousNightlyZotero
            foundLibraries = found.foundLibraries ?? []
        }
    }

    /// Zotero asks in its own window, and stores the answer a moment after this one is back in front.
    func readZoteroAnswer() {
        guard askedZotero else { return }
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(1))
            self?.turn(.refresh)
        }
    }

    @Published var maintenance: MaintenanceResult?

    func maintain(_ action: MaintenanceAction, apply plan: Fingerprint? = nil) {
        enqueue { [self] in try await maintenancePlan(action, apply: plan) }
    }

    private func maintenancePlan(_ action: MaintenanceAction, apply plan: Fingerprint? = nil) async throws {
        maintenance = try await engine.requestSystemMaintenance(.init(action: action, apply: plan))
    }

    private func pickFile(_ picker: SettingsFilePicker, chosen: inout String?) async throws -> Bool {
        guard let hostWindow, hostWindow.attachedSheet == nil else { return false }
        let panel: NSSavePanel = picker.kind == .save ? NSSavePanel() : NSOpenPanel()
        if picker.kind == .folder, let open = panel as? NSOpenPanel {
            open.canChooseFiles = false
            open.canChooseDirectories = true
            open.canCreateDirectories = true
        }
        if let name = picker.name { panel.offer(name, ext: picker.extensions.first) }
        else { panel.allowedContentTypes = UTType.fileTypes(for: picker.extensions) }
        let confirmation = SaveConfirmation()
        if picker.kind == .save { panel.delegate = confirmation }
        panel.title = picker.title
        panel.prompt = picker.button
        guard await panel.beginSheetModal(for: hostWindow) == .OK, let file = panel.url else { return false }
        if var entry = picker.entry {
            if case .exportSettings = entry { entry = .exportSettings(replace: confirmation.confirmed(file)) }
            try await save(.enter(entry: entry, text: file.path))
        } else { chosen = file.path }
        return true
    }

    func diagnosticsFacts(shortcutRegistered: Bool) -> ShellFacts {
        Diagnostics.facts(shortcutRegistered: shortcutRegistered, updates: updateFacts())
    }

    private func copyDiagnostics() async -> Bool {
        let facts = diagnosticsFacts(shortcutRegistered: shortcutRegistered())
        let copied = Diagnostics.copy(await engine.diagnostics(facts))
        notice = PickerWords.text(copied ? .diagnosticsCopied : .requestFailed)
        return copied
    }

    func openPasteAccess() {
        refreshPasteAccess()
        guard saved?.preferences.paste == true, !pasteGranted else { return }
        PermissionHelper.shared.show()
    }

    func change(_ key: SettingsPreference, _ value: PreferenceValue) {
        apply(.set(key: key, value: value))
    }

    /// The row whose new key is being recorded.
    @Published private(set) var recordingKey: SettingsRowId?
    /// The row whose key was asked for last, where its refusal shows.
    @Published private(set) var askedKey: SettingsRowId?

    func recordKey(for row: SettingsRowId) {
        recordingKey = recordingKey == row ? nil : row
    }

    func cancelKeyRecording() { recordingKey = nil }

    /// The pressed key becomes the row's key; Escape alone cancels.
    func recordKey(_ event: NSEvent) -> Bool {
        guard let row = recordingKey, event.type == .keyDown else { return false }
        let flags = event.modifierFlags.intersection([.command, .option, .control, .shift])
        if event.keyCode == 53, flags.isEmpty {
            recordingKey = nil
            return true
        }
        guard let binding = PickerActionKey.binding(for: event) else { return true }
        recordingKey = nil
        setKey(row, binding)
        return true
    }

    func setKey(_ row: SettingsRowId, _ binding: String?) {
        guard saved != nil else { return }
        askedKey = row
        apply(.setKey(binding: binding, row: row))
    }

    private func openFileForEditing() async throws {
        let file = try await engine.settingsFile()
        self.file = file
        openFile(URL(fileURLWithPath: file.path))
    }

    func openSettingsFile() { enqueue { [self] in try await openFileForEditing() } }

    func apply(_ request: SettingsChangeRequest, afterSaving: (() -> Void)? = nil) {
        enqueue { [self] in
            problem = nil
            notice = nil
            try await save(request)
            afterSaving?()
            if screen != nil { turn(.refresh) }
        }
    }

    private struct SettingsSaveFailed: Error {}

    private func save(_ request: SettingsChangeRequest) async throws {
        let before = resetUndo?.token
        let result: SettingsResult
        if case let .set(key, value) = request {
            do { result = try await engine.setPreference(key, value) }
            catch let rejected as EngineClient.Rejected { throw rejected }
            catch {
                // A dropped write reply can be confirmed by a read, never by another write.
                result = try await engine.readSettings()
                if result.preferences.value(key) != value {
                    useSaved(result)
                    throw SettingsSaveFailed()
                }
            }
        } else if case let .setEditorEndpoint(on) = request {
            result = try await engine.setEditorEndpoint(on)
        } else {
            result = try await engine.changeSettings(request)
        }
        useSaved(result)
        if case .resetPage = request, screen?.reset?.automaticUpdates == true, updates?.automatic == false {
            updates?.automatic = true
            if resetUndo?.token == before {
                showUndo(SettingsUndo(label: PickerWords.text(.undo), seconds: 6,
                    text: SettingsDeclaration.text("settings-page-reset-done"), token: 0))
            }
            restoreNativeReset = { [weak self] in
                if self?.updates?.automatic == true { self?.updates?.automatic = false }
            }
        }
    }

    func undoReset() {
        guard let undo = resetUndo, !busy else { return }
        let restore = restoreNativeReset
        resetUndo = nil
        restoreNativeReset = nil
        undoExpiry?.cancel()
        if undo.token == 0 { restore?() }
        else { apply(.undoReset(token: undo.token), afterSaving: restore) }
    }

    func confirmSaved(_ reply: SettingsResult) {
        useSaved(reply)
        if screen != nil { turn(.refresh) }
    }

    func settingsChanged(_ reply: SettingsResult) {
        // Keep an in-flight write's notices and Undo receipt on its own reply.
        if screen != nil || hostWindow != nil { turn(.refresh) }
        else { useSaved(reply, notifying: false) }
    }

    private func useSaved(_ reply: SettingsResult, notifying: Bool = true) {
        let undo = reply.resetUndo.flatMap { $0.token == resetUndo?.token ? nil : $0 }
        if let undo { showUndo(undo) }
        saved = reply
        // An Undo receipt already says what happened.
        if undo == nil, let message = reply.notice { notice = message }
        file = reply.file
        libraries.read(reply)
        if notifying { applied(reply) }
    }

    /// Holds the Undo receipt while the pointer is on it; leaving starts its time again.
    func holdUndo(_ held: Bool) {
        guard let undo = resetUndo else { return }
        undoExpiry?.cancel()
        if !held { expireUndo(undo) }
    }

    private func showUndo(_ undo: SettingsUndo) {
        resetUndo = undo
        restoreNativeReset = nil
        undoExpiry?.cancel()
        expireUndo(undo)
    }

    private func expireUndo(_ undo: SettingsUndo) {
        undoExpiry = Task { [weak self] in
            try? await Task.sleep(for: .seconds(Int(undo.seconds)))
            guard !Task.isCancelled else { return }
            self?.resetUndo = nil
            self?.restoreNativeReset = nil
        }
    }
}
