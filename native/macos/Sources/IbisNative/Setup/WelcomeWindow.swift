import AppKit
import CIbisNative
import SwiftUI

@MainActor
final class WelcomeWindow: NSWindowController, NSWindowDelegate {
    private let model: SettingsModel
    private let shortcuts: OpeningShortcuts
    private let loginItem: LoginItem
    private let setup = WelcomeSetup()

    init(engine: EngineClient, shortcuts: OpeningShortcuts, loginItem: LoginItem, libraries: LibrarySources,
         updates: UpdateStatus?, chooseLibrary: @escaping (NSWindow, URL?) -> Void,
         connectSource: @escaping () -> Void, openLibrary: @escaping () -> Void,
         tryPractice: @escaping () -> Void, startCiting: @escaping () -> Void,
         applied: @escaping (SettingsResult) -> Void) {
        let model = SettingsModel(engine: engine, libraries: libraries, updates: updates) { [weak shortcuts] saved in
            shortcuts?.restore(saved.shortcut, firstRun: saved.firstRun)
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
        let host = NSHostingController(rootView: WelcomeView(
            model: model, setup: setup, shortcuts: shortcuts, loginItem: loginItem, libraries: libraries,
            choose: { [weak window] in if let window { chooseLibrary(window, nil) } },
            connect: connectSource,
            openLibrary: { [weak self] in self?.close(); openLibrary() },
            practice: { [setup] in
                setup.landed = nil
                tryPractice()
            },
            finish: { [weak self] in self?.close(); startCiting() },
            close: { [weak self] in self?.close() }
        ))
        host.sizingOptions = []
        window.keepSize(showing: host)
    }

    required init?(coder: NSCoder) { nil }

    override func showWindow(_ sender: Any?) {
        if window?.isVisible != true {
            setup.step = .library
            setup.landed = nil
            window?.center()
        }
        super.showWindow(sender)
        window?.makeKeyAndOrderFront(sender)
        refreshFacts()
        model.discoverLibrary()
    }

    var answersShortcut: Bool {
        window?.isKeyWindow == true && setup.step == .practice && !shortcuts.recording
    }

    func practiceLanded(_ citation: String) -> Bool {
        guard window?.isVisible == true, setup.step == .practice else { return false }
        setup.landed = citation
        return true
    }

    func showStepForReview(_ step: OnboardingStepId) {
        setup.step = step
        if step == .writing { setup.places = [.latex, .word] }
    }

    func recordShortcut() { shortcuts.beginRecording() }

    /// Also as the window opens: behind another app it never becomes key.
    private func refreshFacts() {
        loginItem.refresh()
        model.read()
    }

    func windowDidBecomeKey(_ notification: Notification) { refreshFacts() }

    /// Skipping the practice page must not leave the shortcut off.
    func windowWillClose(_ notification: Notification) { shortcuts.enableRegistration() }

    func windowDidResignKey(_ notification: Notification) { shortcuts.cancelRecording() }
    override func cancelOperation(_ sender: Any?) { close() }
    func didSave(_ saved: SettingsResult) { model.confirmSaved(saved) }
    func settingsChanged(_ saved: SettingsResult) { model.settingsChanged(saved) }

    var libraryExtensions: [String] { model.saved?.libraryExtensions ?? [] }
    func loadForReview() -> Bool { !model.busy && model.saved != nil }
    var reviewAnchors: [PickerStore.Anchor: CGRect] { setup.reviewAnchors }
}

@MainActor
private final class WelcomeHostWindow: NSWindow {
    private let shortcuts: OpeningShortcuts

    init(shortcuts: OpeningShortcuts) {
        self.shortcuts = shortcuts
        let preferred = MacLayout.welcomeSize
        let visible = NSScreen.main?.visibleFrame.size ?? preferred
        let size = CGSize(width: min(preferred.width, visible.width), height: min(preferred.height, visible.height))
        super.init(contentRect: NSRect(origin: .zero, size: size),
                   styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
                   backing: .buffered, defer: false)
        titlebarAppearsTransparent = true
        titleVisibility = .hidden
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
    @Published var step = OnboardingStepId.library
    @Published var places: [WritingPlace] = []
    @Published var landed: String?
    var reviewAnchors: [PickerStore.Anchor: CGRect] = [:]
}

private struct WelcomeView: View {
    @ObservedObject var model: SettingsModel
    @ObservedObject var setup: WelcomeSetup
    @ObservedObject var shortcuts: OpeningShortcuts
    @ObservedObject var loginItem: LoginItem
    @ObservedObject var libraries: LibrarySources
    let choose: () -> Void
    let connect: () -> Void
    let openLibrary: () -> Void
    let practice: () -> Void
    let finish: () -> Void
    let close: () -> Void
    @FocusState private var focusedRow: SettingsRowId?

    private var declaration: Onboarding { SettingsDeclaration.onboarding }
    private var text: (String) -> String { SettingsDeclaration.text }
    private var steps: [OnboardingStep] { declaration.steps }
    private var index: Int { steps.firstIndex { $0.id == setup.step } ?? 0 }
    private var current: OnboardingStep { steps[index] }

    var body: some View {
        VStack(spacing: DesignTokens.gapRelated) {
            HStack {
                Text(SettingsDeclaration.text("onboarding-progress", "\(index + 1)")
                    .replacingOccurrences(of: "{IBIS_COUNT}", with: "\(steps.count)"))
                    .foregroundStyle(.secondary)
                Spacer()
                Button(text("onboarding-card-close"), action: close)
                    .keyboardShortcut(.cancelAction)
            }
            Form {
                Section {
                    Text(text(current.title)).font(.title).accessibilityAddTraits(.isHeader)
                    Text(text(current.line)).foregroundStyle(.secondary)
                }
                switch setup.step {
                case .library: library
                case .practice: practicePage.onAppear { shortcuts.enableRegistration() }
                case .writing: writing
                }
                if let problem = model.problem ?? libraries.replacementMessage {
                    Text(problem).foregroundStyle(.secondary)
                }
            }
            .formStyle(.grouped)
            .id(setup.step)
            .safeAreaBar(edge: .bottom, spacing: 0) { navigation }
            .scrollEdgeEffectStyle(.hard, for: .bottom)
        }
        .padding(.horizontal, DesignTokens.gapPage)
        .dynamicTypeSize((model.saved?.preferences.textSize ?? .default).dynamicTypeSize)
        .onPreferenceChange(AnchorFrames.self) { setup.reviewAnchors = $0 }
    }

    private var navigation: some View {
        HStack {
            Button(text("onboarding-back")) { setup.step = steps[index - 1].id }
                .disabled(index == 0)
            Spacer()
            if setup.step == .library {
                Button(text("settings-welcome-library-button"), action: openLibrary)
            }
            if setup.step == .practice, setup.landed == nil {
                Button(text(declaration.skipPractice)) { setup.step = .writing }
            }
            Button(text(current.next)) {
                if index == steps.count - 1 { finish() }
                else { setup.step = steps[index + 1].id }
            }
            .buttonStyle(.borderedProminent)
            .keyboardShortcut(.defaultAction)
            .disabled(model.busy || libraries.isReplacing || (setup.step == .practice && setup.landed == nil))
            .anchor(.systemButton, if: ReviewState.requested != nil)
        }
        .padding(.vertical, DesignTokens.gapRelated)
    }

    @ViewBuilder private var library: some View {
        Section {
            if libraries.saved?.file != nil { SavedLibrarySummary(libraries: libraries) }
            Button(text(declaration.file), action: choose)
            Button(text("settings-welcome-connect"), action: connect)
            Button(text(declaration.sample)) {
                setup.step = .practice
                practice()
            }
        }
        .disabled(model.busy || libraries.isReplacing)
        if model.foundLibraries.contains(where: { $0.file != libraries.saved?.file }) {
            Section(text("settings-found-title")) {
                FoundLibraryRows(model: model, libraries: libraries)
            }
        }
    }

    @ViewBuilder private var practicePage: some View {
        Section {
            Text([text(declaration.trySentence), setup.landed].compactMap { $0 }.joined(separator: " "))
                .textSelection(.enabled)
            Button(text(setup.landed == nil ? declaration.tryOpen : declaration.tryDoneButton), action: practice)
        }
        DisclosureGroup(text("settings-more")) {
            ForEach(declaration.moves, id: \.self) { tip in
                LabeledContent {
                    if let keys = tip.keys { PickerKeycap(glyph: keys) }
                } label: {
                    Text(text(tip.title))
                    Text(text(tip.line)).foregroundStyle(.secondary)
                }
            }
        }
    }

    private var writing: some View {
        Group {
            Section {
                ForEach(declaration.writing, id: \.id) { place in
                    Toggle(isOn: Binding(get: { setup.places.contains(place.id) }, set: { enabled in
                        var places = setup.places.filter { $0 != place.id }
                        if enabled { places.append(place.id) }
                        model.apply(.chooseWritingPlaces(places: places)) { setup.places = places }
                    })) {
                        Text(text(place.title))
                        if let format = place.keyFormat, format == model.saved?.defaultKeyFormat, let example = place.example {
                            Text(example).foregroundStyle(.secondary)
                        }
                    }
                    .toggleStyle(.checkbox)
                }
            } footer: {
                Text(text(declaration.writingFooter))
            }
            .disabled(model.busy)
            DisclosureGroup(text(declaration.integrationsTitle)) {
                ForEach(declaration.integrations, id: \.id) { row in
                    if case let .openLink(address) = row.binding, let url = URL(string: address) {
                        Link(text(row.label), destination: url)
                    } else {
                        settingsRow(row)
                    }
                }
            }
            Section {
                settingsRow(declaration.shortcut)
                ForEach(declaration.quickSettings, id: \.id) { row in settingsRow(row) }
            } footer: {
                Text(text(shortcuts.active == nil || shortcuts.registrationIssue != nil ? "setup-open-without-shortcut" : declaration.home))
            }
        }
    }

    private func settingsRow(_ row: SettingsRow) -> some View {
        SettingsRowView(row: row, model: model, shortcuts: shortcuts, loginItem: loginItem,
                        libraries: libraries, reloadLibrary: {}, focus: $focusedRow)
    }
}
