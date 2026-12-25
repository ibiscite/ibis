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

    init(engine: EngineClient, shortcuts: OpeningShortcuts, loginItem: LoginItem,
         libraries: LibrarySources? = nil,
         pasteAccess: @escaping () -> Bool = { ibis_native_paste_granted() },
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
        let model = SettingsModel(engine: engine, libraries: libraries, pasteAccess: pasteAccess,
                                  updates: updates, updateFacts: updateFacts, openFile: openFile) { [weak shortcuts] saved in
            shortcuts?.restore(saved.shortcut, firstRun: saved.firstRun, keys: saved.keys)
            applied(saved)
        }
        self.model = model
        let window = SettingsHostWindow(shortcuts: shortcuts)
        model.hostWindow = window
        model.chooseLibrary = { [weak window] in if let window { chooseLibrary(window) } }
        window.recordPickerKey = { [weak model] event in model?.recordKey(event) ?? false }
        window.isReleasedWhenClosed = false
        super.init(window: window)
        let host = NSHostingController(rootView: SettingsRoot(
            model: model, shortcuts: shortcuts, loginItem: loginItem, libraries: libraries, aiAdditions: aiAdditions,
            reloadLibrary: { [weak model] in
                reloadLibrary()
                model?.read()
            }))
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
        shortcuts.cancelRecording()
        model.cancelKeyRecording()
    }

    func show(_ pane: SettingsPane) {
        model.choose(pane)
        showWindow(nil)
    }

    /// One page's detail, opened from outside Settings, with Back to the page.
    func show(_ pane: SettingsPane, detail: SettingsDetailTarget) {
        show(pane)
        model.details = [detail]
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

    func revealForReview(_ row: SettingsRowId) {
        guard let match = model.matches.first(where: { $0.id == row }) else { return }
        model.reveal(match)
    }

    func recordShortcutForReview(_ event: NSEvent) -> Bool {
        shortcuts.beginRecording()
        window?.sendEvent(event)
        return shortcuts.issue == .shortcutInUse
    }

    func showAboutLinksForReview() { model.details = [.aboutLinks] }

    var reviewMatches: [SettingsMatch] { model.matches }
    var reviewSidebar: [PickerStore.Anchor: CGRect] { model.reviewSidebar }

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

/// One jump to a row; asking again for the same row is a new jump.
struct SettingsReveal: Equatable {
    let row: SettingsRowId
    var fromSearch = false
    let id = UUID()
}

/// What Settings shows: the saved settings the engine returns, the chosen pane and the search.
@MainActor
final class SettingsModel: ObservableObject {
    weak var hostWindow: NSWindow?
    var reviewSidebar: [PickerStore.Anchor: CGRect] = [:]
    @Published private(set) var saved: SettingsResult? {
        didSet { if saved?.preferences != oldValue?.preferences { values = saved?.preferences.values ?? [:] } }
    }
    /// Each saved preference by key, read once per reply rather than once per row drawn.
    private var values: [String: PreferenceValue] = [:]

    func preference(_ key: SettingsPreference) -> PreferenceValue? { values[key.rawValue] }

    func dependencyMet(for row: SettingsRow) -> Bool {
        switch row.enabledWhen {
        case nil: true
        case let .on(key): preference(key)?.isOn == true
        }
    }

    @Published private(set) var busy = false {
        didSet {
            guard !busy, readWhenIdle else { return }
            Task { [weak self] in
                guard let self, !busy, readWhenIdle else { return }
                readWhenIdle = false
                read(notifying: false)
            }
        }
    }
    private var readWhenIdle = false
    private var readingSettings = false
    private var pendingEmail: String?
    private var askedZotero = false
    @Published var details: [SettingsDetailTarget] = []
    @Published private(set) var detailRevision = 0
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
    private var choosingFile = false
    /// Opens the picker's Choose Library sheet over this window.
    var chooseLibrary: () -> Void = {}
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
    /// Counts saves made outside this window, so an older reply here reads again.
    private var savedElsewhere = 0
    let engine: EngineClient
    private lazy var searchEngine = engine.separateConnection()
    private let libraries: LibrarySources
    private let pasteAccess: () -> Bool
    private let openFile: (URL) -> Void
    private let applied: (SettingsResult) -> Void
    /// The updater, in builds that have one.
    let updates: UpdateStatus?
    private let updateFacts: () -> UpdateFacts?
    var capabilities: SettingsCapabilities { SettingsCapabilities(updates: updates != nil) }

    init(engine: EngineClient, libraries: LibrarySources? = nil,
         pasteAccess: @escaping () -> Bool = { ibis_native_paste_granted() },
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
        pane = .general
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

    func choose(_ pane: SettingsPane) {
        if pane != self.pane {
            notice = nil
            if saved != nil { problem = nil }
        }
        self.pane = pane
        if pane == .libraries { discoverLibrary() }
        revealed = nil
        details.removeAll()
    }

    /// Up and down arrows in the search field move through the results.
    func moveHighlight(_ step: Int) -> Bool {
        let matches = matches
        guard !matches.isEmpty else { return false }
        let index = matches.firstIndex { $0.id == highlighted } ?? -step
        highlighted = matches[min(max(index + step, 0), matches.count - 1)].id
        return true
    }

    @discardableResult
    func revealHighlighted() -> Bool {
        guard let match = matches.first(where: { $0.id == highlighted }) ?? matches.first else { return false }
        reveal(match)
        return true
    }

    func reveal(_ match: SettingsMatch) {
        choose(match.pane)
        highlighted = match.id
        revealed = SettingsReveal(row: match.row.id, fromSearch: true)
    }

    func read(notifying: Bool = true) {
        guard !choosingFile else { return }
        send(reading: true, notifying: notifying) { [engine] in try await engine.readSettings() }
    }

    func refreshPasteAccess() {
        pasteGranted = pasteAccess()
        screenGranted = CGPreflightScreenCaptureAccess()
    }

    func discoverLibrary() {
        Task {
            guard let found = try? await engine.discoverZotero() else { return }
            librarySources = found.librarySources?.sources ?? []
            libraryManager = found.librarySources?.manager
            // Pictures never show what is on this Mac.
            guard ReviewState.requested == nil else { return }
            zoteroPresence = found.zoteroPresence
            previousNightlyZotero = found.previousNightlyZotero
            foundLibraries = found.foundLibraries ?? []
        }
    }

    func apply(_ request: SettingsChangeRequest, afterSaving: (() -> Void)? = nil) {
        send(afterSaving: afterSaving) { [engine] in try await engine.changeSettings(request) }
    }

    func applyDetail(_ request: SettingsChangeRequest, back: Bool) {
        let path = details
        askedZotero = request == .askZotero
        send(afterSaving: { [weak self] in
            if back, self?.details == path { _ = self?.details.popLast() }
        }) { [engine] in try await engine.changeSettings(request) }
    }

    func refreshDetails() { detailRevision += 1 }

    /// Zotero asks in its own window, and stores the answer a moment after this one is back in front.
    func readZoteroAnswer() {
        guard askedZotero else { return }
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(1))
            self?.refreshDetails()
        }
    }

    func changeAssistant(_ request: SettingsAiChangeRequest) {
        guard !busy else { return }
        busy = true
        notice = nil
        problem = nil
        Task {
            defer {
                busy = false
                refreshDetails()
            }
            do {
                notice = try await engine.changeAiSettings(request).outcome
            } catch {
                problem = pickerError(error)
            }
        }
    }

    /// Repair or Remove Ibis: first the plan to confirm, then what happened.
    @Published var maintenance: MaintenanceResult?

    func maintain(_ action: MaintenanceAction, apply plan: Fingerprint? = nil) {
        guard !busy else { return }
        busy = true
        notice = nil
        problem = nil
        Task {
            defer { busy = false }
            do {
                maintenance = try await engine.maintain(MaintenanceRequest(action: action, apply: plan))
            } catch {
                problem = pickerError(error)
            }
        }
    }

    func resetPage(_ pane: SettingsPane) {
        let priorUndo = resetUndo?.token
        send(afterSaving: { [weak self] in
            guard let self, pane == .general else { return }
            guard updates?.automatic == false else { return }
            updates?.automatic = true
            if resetUndo?.token == priorUndo {
                showUndo(SettingsUndo(label: PickerWords.text(.undo), seconds: 6,
                    text: SettingsDeclaration.text("settings-page-reset-done"), token: 0))
            }
            restoreNativeReset = { [weak self] in
                if self?.updates?.automatic == true { self?.updates?.automatic = false }
            }
        }) { [engine] in try await engine.changeSettings(.resetPage(page: pane)) }
    }

    func backup(_ file: URL, importing: Bool) {
        guard !busy else { return }
        busy = true
        notice = nil
        problem = nil
        Task {
            defer { busy = false }
            do {
                let message = try await engine.backupSettings(file, importing: importing)
                if importing {
                    let reply = try await engine.readSettings()
                    useSaved(reply)
                    notice = reply.resetUndo == nil ? message : nil
                } else {
                    notice = message
                }
            } catch { problem = pickerError(error) }
        }
    }

    func pickProjectFile(_ project: String) {
        guard let hostWindow, hostWindow.attachedSheet == nil, !busy, !choosingFile else { return }
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [UTType(filenameExtension: "bib")].compactMap { $0 }
        choosingFile = true
        panel.beginSheetModal(for: hostWindow) { [weak self] response in
            guard let self else { return }
            choosingFile = false
            guard response == .OK, let file = panel.url else { return }
            applyDetail(.setProjectFile(file: file.path, name: project), back: false)
        }
    }

    func pickFile(_ purpose: SettingsFilePurpose) {
        guard let hostWindow, hostWindow.attachedSheet == nil, !busy, !choosingFile else { return }
        let saving = purpose == .exportSettings || purpose == .keptBib
        let panel: NSSavePanel = saving ? NSSavePanel() : NSOpenPanel()
        let styleType = UTType(filenameExtension: "csl") ?? .xml
        switch purpose {
        case .importPreflight:
            panel.allowedContentTypes = ["bib", "bibtex", "biblatex", "ris", "xml"].compactMap { UTType(filenameExtension: $0) }
        case .installDirectory, .backupFolder:
            guard let open = panel as? NSOpenPanel else { return }
            open.canChooseFiles = false
            open.canChooseDirectories = true
            open.canCreateDirectories = purpose != .installDirectory
        case .importStyle: panel.allowedContentTypes = [styleType]
        case .keptBib: panel.offer("Library.bib", ext: "bib")
        default: panel.allowedContentTypes = [.json]
        }
        if purpose == .exportSettings {
            let date = Date.now.formatted(.iso8601.year().month().day().dateSeparator(.dash))
            panel.nameFieldStringValue = "ibis-settings-\(date).json"
        }
        choosingFile = true
        panel.beginSheetModal(for: hostWindow) { [weak self] response in
            guard let self else { return }
            defer { choosingFile = false }
            guard response == .OK, let file = panel.url else { return }
            switch purpose {
            case .importPreflight:
                let target = SettingsDetailTarget.importPreflight(file: file.path)
                if case .importPreflight? = details.last { details[details.count - 1] = target }
                else { details.append(target) }
            case .importStyle: apply(.importStyle(file: file.path))
            case .keptBib: apply(.keepBib(file: file.path))
            case .installDirectory: apply(.installCli(directory: file.path))
            case .backupFolder: apply(.setBackupFolder(folder: file.path))
            default: backup(file, importing: purpose == .importSettings)
            }
        }
    }

    func diagnosticsFacts(shortcutRegistered: Bool) -> ShellFacts {
        Diagnostics.facts(shortcutRegistered: shortcutRegistered, updates: updateFacts())
    }

    func copyDiagnostics(shortcutRegistered: Bool) {
        let page = pane
        notice = nil
        if saved != nil { problem = nil }
        let facts = diagnosticsFacts(shortcutRegistered: shortcutRegistered)
        Task {
            let copied = Diagnostics.copy(await engine.diagnostics(facts))
            guard pane == page else { return }
            notice = PickerWords.text(copied ? .diagnosticsCopied : .requestFailed)
        }
    }

    func openPasteAccess() {
        refreshPasteAccess()
        guard saved?.preferences.paste == true, !pasteGranted else { return }
        PermissionHelper.shared.show()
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

    func setUnpaywallEmail(_ email: String) {
        if readingSettings {
            pendingEmail = email
            return
        }
        let trimmed = email.trimmingCharacters(in: .whitespacesAndNewlines)
        send { [engine] in try await engine.setUnpaywallEmail(trimmed.isEmpty ? nil : trimmed) }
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
        let restore = restoreNativeReset
        resetUndo = nil
        restoreNativeReset = nil
        undoExpiry?.cancel()
        if undo.token == 0 { restore?() }
        else { send(afterSaving: restore) { [engine] in try await engine.undoSettingsReset(undo.token) } }
    }

    func confirmSaved(_ reply: SettingsResult) {
        savedElsewhere += 1
        useSaved(reply)
    }

    func settingsChanged(_ reply: SettingsResult) {
        // Keep an in-flight write's notices and Undo receipt on its own reply.
        if busy { readWhenIdle = true }
        else { useSaved(reply, notifying: false) }
    }

    private func useSaved(_ reply: SettingsResult, notifying: Bool = true) {
        if let undo = reply.resetUndo, undo.token != resetUndo?.token {
            showUndo(undo)
        }
        saved = reply
        if let message = reply.notice { notice = message }
        refreshDetails()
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

    private func send(confirming matches: (@Sendable (SettingsResult) -> Bool)? = nil,
                      reading: Bool = false, notifying: Bool = true,
                      afterSaving: (() -> Void)? = nil,
                      request: @escaping () async throws -> SettingsResult) {
        guard !busy else { return }
        readingSettings = reading
        busy = true
        notice = nil
        problem = nil
        let revision = savedElsewhere
        Task {
            defer {
                readingSettings = false
                busy = false
                if let email = pendingEmail {
                    pendingEmail = nil
                    setUnpaywallEmail(email)
                }
            }
            var reply: SettingsResult?
            do {
                reply = try await request()
            } catch let error as EngineClient.Rejected where !reading {
                problem = error.data.text
                return
            } catch {
                reply = nil
            }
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
                useSaved(reply, notifying: notifying)
                if confirmed { afterSaving?() }
                else { problem = PickerWords.text(.settingsSaveFailed) }
            } else {
                if reading && revision == savedElsewhere { saved = nil }
                if saved == nil { file = try? await engine.settingsFile() }
                problem = PickerWords.text(reading ? .settingsReadFailed : .settingsSaveFailed)
            }
        }
    }
}
