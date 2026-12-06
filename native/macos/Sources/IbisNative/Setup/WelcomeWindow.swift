import AppKit
import SwiftUI
import UniformTypeIdentifiers

@MainActor
final class WelcomeWindow: NSWindowController, NSWindowDelegate {
    private let model: SettingsModel
    private let shortcuts: OpeningShortcuts
    private let loginItem: LoginItem
    private let setup = WelcomeSetup()

    init(engine: EngineClient, shortcuts: OpeningShortcuts, loginItem: LoginItem, libraries: LibrarySources,
         updates: UpdateStatus?, chooseLibrary: @escaping (NSWindow, URL?) -> Void,
         openPicker: @escaping () -> Void, tryPractice: @escaping () -> Void,
         showShortcutCard: @escaping () -> Void, openAiSettings: @escaping () -> Void,
         openOnlineSettings: @escaping () -> Void,
         applied: @escaping (SettingsResult) -> Void) {
        let model = SettingsModel(engine: engine, libraries: libraries, updates: updates) { [weak shortcuts] saved in
            shortcuts?.restore(saved.shortcut)
            applied(saved)
        }
        self.model = model
        self.shortcuts = shortcuts
        self.loginItem = loginItem
        let window = WelcomeHostWindow(shortcuts: shortcuts)
        window.title = SettingsDeclaration.text(SettingsDeclaration.onboarding.title)
        window.isReleasedWhenClosed = false
        super.init(window: window)
        window.delegate = self
        window.contentViewController = NSHostingController(rootView: WelcomeView(
            model: model, setup: setup, shortcuts: shortcuts, loginItem: loginItem, libraries: libraries,
            choose: { [weak window] in if let window { chooseLibrary(window, nil) } },
            create: { [weak window] in
                guard let window else { return }
                let panel = NSSavePanel()
                panel.allowedContentTypes = [UTType(filenameExtension: "bib") ?? .plainText]
                panel.nameFieldStringValue = SettingsDeclaration.text("settings-welcome-filename")
                panel.beginSheetModal(for: window) { response in
                    if response == .OK, let file = panel.url {
                        model.apply(.createFile(file: file.path))
                    }
                }
            },
            open: { [weak self, setup] in
                self?.close()
                if setup.sample { tryPractice() } else { openPicker() }
            },
            showShortcutCard: { [weak self] in self?.close(); showShortcutCard() },
            openAiSettings: openAiSettings, openOnlineSettings: openOnlineSettings
        ))
    }

    required init?(coder: NSCoder) { nil }

    override func showWindow(_ sender: Any?) {
        if window?.isVisible != true { window?.center() }
        super.showWindow(sender)
        window?.makeKeyAndOrderFront(sender)
        refreshFacts()
        model.discoverLibrary()
    }

    func expandSetup() { setup.expanded = true }
    func recordShortcut() { shortcuts.beginRecording() }

    private func refreshFacts() {
        model.refreshPasteAccess()
        loginItem.refresh()
        model.read()
    }

    func windowDidBecomeKey(_ notification: Notification) { refreshFacts() }
    func windowDidResignKey(_ notification: Notification) { shortcuts.cancelRecording() }
    override func cancelOperation(_ sender: Any?) { close() }
    func didSave(_ saved: SettingsResult) { model.confirmSaved(saved) }

    var libraryExtensions: [String] { model.saved?.libraryExtensions ?? [] }
    static func isFirstRun(_ saved: SettingsResult) -> Bool { saved.libraries.isEmpty }
    func loadForReview() -> Bool { !model.busy && model.saved != nil }
}

@MainActor
private final class WelcomeHostWindow: NSWindow {
    private let shortcuts: OpeningShortcuts

    init(shortcuts: OpeningShortcuts) {
        self.shortcuts = shortcuts
        super.init(contentRect: NSRect(x: 0, y: 0, width: 520, height: 400),
                   styleMask: [.titled, .closable], backing: .buffered, defer: false)
    }

    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        shortcuts.recordKey(event) || super.performKeyEquivalent(with: event)
    }

    override func sendEvent(_ event: NSEvent) {
        if event.type == .leftMouseDown || event.type == .rightMouseDown { shortcuts.cancelRecording() }
        if shortcuts.recordKey(event) { return }
        super.sendEvent(event)
    }
}

@MainActor
private final class WelcomeSetup: ObservableObject {
    @Published var expanded = false
    @Published var sample = false
    @Published var shortcutCardShown = false
}

private struct WelcomeView: View {
    @ObservedObject var model: SettingsModel
    @ObservedObject var setup: WelcomeSetup
    @ObservedObject var shortcuts: OpeningShortcuts
    @ObservedObject var loginItem: LoginItem
    @ObservedObject var libraries: LibrarySources
    @ObservedObject private var word = WordPane.shared
    let choose: () -> Void
    let create: () -> Void
    let open: () -> Void
    let showShortcutCard: () -> Void
    let openAiSettings: () -> Void
    let openOnlineSettings: () -> Void
    @State private var practiceQuery = ""
    @State private var practiceText: String?
    @State private var practiceCompleted = false
    @State private var doiShown = false
    @State private var doi = ""
    @State private var doiCitation: String?
    @State private var doiProblem: String?
    @State private var checkingDoi = false

    private var declaration: Onboarding { SettingsDeclaration.onboarding }
    private var text: (String) -> String { SettingsDeclaration.text }

    var body: some View {
        VStack(spacing: 0) {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    Text(text(declaration.job)).font(.headline)
                    if let source = libraries.saved {
                        LabeledContent(source.name, value: source.status)
                    }
                    if let problem = model.problem ?? libraries.replacementMessage {
                        Text(problem).foregroundStyle(NativeInk.quietText)
                    }
                    libraryChoices
                    if model.previousNightlyZotero == .available, libraries.saved == nil {
                        Button(PickerWords.text(.usePreviousZotero)) { model.apply(.restoreNightly) }
                    }
                    practice
                    DisclosureGroup(text(declaration.optionalTitle), isExpanded: $setup.expanded) {
                        VStack(alignment: .leading, spacing: 8) {
                            ForEach(declaration.optional.filter { model.capabilities.supports($0.row) }, id: \.row.id) { item in
                                optional(item)
                            }
                        }
                        .padding(.top, 8)
                    }
                }
                .padding(.horizontal, 24)
                .padding(.vertical, 16)
            }
            Divider()
            HStack {
                Text(shortcuts.recording ? PickerWords.text(.recordShortcut)
                     : shortcuts.active?.label ?? PickerWords.text(.shortcutNotAssigned))
                    .monospaced()
                Button(text(declaration.change)) { shortcuts.beginRecording() }
                Spacer()
                Button(text(declaration.open), action: open)
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
                    .disabled((libraries.saved == nil && !setup.sample) || model.busy || libraries.isReplacing)
            }
            .padding(.horizontal, 24)
            .padding(.vertical, 12)
        }
        .frame(width: 520, height: 400)
    }

    private var libraryChoices: some View {
        Grid(horizontalSpacing: 8, verticalSpacing: 8) {
            GridRow {
                if let presence = model.zoteroPresence, presence != .absent {
                    Button(text(declaration.zotero)) { setup.sample = false; model.apply(.chooseZotero) }
                }
                Button(text(declaration.file)) { setup.sample = false; choose() }
            }
            GridRow {
                Button(text(declaration.create)) { setup.sample = false; create() }
                Button(text(declaration.sample)) { chooseSample() }
            }
        }
        .disabled(model.busy || libraries.isReplacing)
    }

    private var practice: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text(text(declaration.practice)).font(.headline)
                Spacer()
                Button(text(declaration.doi)) { doiShown.toggle() }
            }
            TextField(text("settings-welcome-practice-prompt"), text: $practiceQuery)
                .onSubmit { practiceCompleted = practiceText != nil }
                .task(id: practiceQuery) {
                    practiceCompleted = false
                    practiceText = nil
                    guard !practiceQuery.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
                    do {
                        let preview = try await model.practiceCitation(practiceQuery)
                        if !Task.isCancelled { practiceText = preview }
                    } catch {}
                }
            if let practiceText { Text(practiceText).textSelection(.enabled) }
            if doiShown { doiLookup }
        }
    }

    private var doiLookup: some View {
        VStack(alignment: .leading) {
            if model.saved?.preferences.onlineActions == true {
                HStack {
                    TextField(text("settings-doi-field"), text: $doi).onSubmit(lookup)
                    Button(text("settings-doi-lookup"), action: lookup).disabled(checkingDoi || doi.isEmpty)
                }
                if let doiCitation {
                    LabeledContent {
                        Button(PickerWords.text(.copyCitation)) {
                            NSPasteboard.general.clearContents()
                            NSPasteboard.general.setString(doiCitation, forType: .string)
                        }
                    } label: { Text(doiCitation).textSelection(.enabled) }
                }
                if let doiProblem { Text(doiProblem).foregroundStyle(NativeInk.quietText) }
            } else {
                Text(text("settings-doi-enable"))
                Button(text("settings-permission-online"), action: openOnlineSettings)
            }
        }
    }

    private func lookup() {
        guard !checkingDoi, !doi.isEmpty else { return }
        let value = doi
        checkingDoi = true
        doiProblem = nil
        doiCitation = nil
        Task {
            defer { checkingDoi = false }
            do { doiCitation = try await model.engine.welcomeLookup(value) }
            catch { doiProblem = pickerError(error) }
        }
    }

    private func chooseSample() {
        setup.sample = true
        practiceQuery = "lantern"
    }

    private func optional(_ item: OnboardingAction) -> some View {
        let completed = switch item.action {
        case .allowPaste: model.pasteGranted
        case .setUpLogin: loginItem.status.isOn
        case .setUpWord: word.state == "ready"
        case .openIntegrations: model.aiApps.result?.apps.contains(where: \.connected) == true
        case .tryPractice: practiceCompleted
        case .showShortcutCard: setup.shortcutCardShown
        default: false
        }
        return LabeledContent {
            if completed {
                Image(systemName: "checkmark.circle")
                    .accessibilityLabel(text(declaration.done))
            } else {
                Button(text(item.button)) { perform(item.action) }
            }
        } label: {
            Text(text(item.row.label))
            Text(text(item.row.helpLine)).foregroundStyle(NativeInk.quietText)
        }
        .onAppear {
            if item.action == .setUpWord { word.refresh() }
            if item.action == .openIntegrations { model.aiApps.refresh() }
        }
    }

    private func perform(_ action: SettingsAction) {
        switch action {
        case .allowPaste: model.openPasteAccess()
        case .setUpLogin: loginItem.setEnabled(true)
        case .setUpWord: word.setUp()
        case .openIntegrations: openAiSettings()
        case .tryPractice: practiceQuery = "lantern"
        case .showShortcutCard: setup.shortcutCardShown = true; showShortcutCard()
        default: break
        }
    }
}
