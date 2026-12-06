import AppKit
import SwiftUI

/// The Welcome window: the engine's onboarding steps, one at a time. Each step's rows
/// are Settings rows, drawn by the same views, so their status and fix come from the
/// engine as they do in Settings. It opens on first run and from Help.
@MainActor
final class WelcomeWindow: NSWindowController, NSWindowDelegate {
    let progress: WelcomeProgress
    private let model: SettingsModel
    private let shortcuts: OpeningShortcuts
    private let loginItem: LoginItem

    /// `chooseLibrary` and `reloadLibrary` are the ones Settings uses; `applied`
    /// tells the app what changed, as Settings does.
    init(engine: EngineClient, shortcuts: OpeningShortcuts, loginItem: LoginItem, libraries: LibrarySources,
         updates: UpdateStatus?,
         chooseLibrary: @escaping (NSWindow, URL?) -> Void,
         reloadLibrary: @escaping () -> Void,
         openPicker: @escaping () -> Void,
         tryPractice: @escaping () -> Void,
         showShortcutCard: @escaping () -> Void,
         applied: @escaping (SettingsResult) -> Void) {
        let model = SettingsModel(engine: engine, libraries: libraries, updates: updates) { [weak shortcuts] saved in
            shortcuts?.restore(saved.shortcut)
            applied(saved)
        }
        self.model = model
        self.shortcuts = shortcuts
        self.loginItem = loginItem
        let progress = WelcomeProgress(capabilities: model.capabilities)
        self.progress = progress
        let window = WelcomeHostWindow(shortcuts: shortcuts)
        window.title = SettingsDeclaration.text(SettingsDeclaration.onboarding.title)
        window.titlebarAppearsTransparent = true
        window.isReleasedWhenClosed = false
        super.init(window: window)
        let close: () -> Void = { [weak self] in self?.close() }
        let view = WelcomeView(
            progress: progress, model: model, shortcuts: shortcuts, loginItem: loginItem, libraries: libraries,
            fixLibrary: { [weak self, weak model] fix in
                guard let window = self?.window else { return }
                switch fix {
                case .reloadLibrary:
                    reloadLibrary()
                    model?.read()
                case .locateLibrary: chooseLibrary(window, libraries.missingFile)
                default: chooseLibrary(window, nil)
                }
            },
            perform: { action in
                close()
                switch action {
                case .showShortcutCard: showShortcutCard()
                case .openPicker: openPicker()
                case .tryPractice: tryPractice()
                default: break
                }
            }, done: close)
        window.contentViewController = NSHostingController(rootView: view)
        window.delegate = self
    }

    required init?(coder: NSCoder) { nil }

    /// Opens at the first step, with the engine's current settings.
    override func showWindow(_ sender: Any?) {
        showWindow(sender, startingAt: nil)
    }

    func showWindow(_ sender: Any?, startingAt step: OnboardingStepId?) {
        if window?.isVisible != true {
            progress.index = 0
            window?.center()
        }
        if let step, let index = progress.steps.firstIndex(where: { $0.id == step }) {
            progress.index = index
        }
        super.showWindow(sender)
        window?.makeKeyAndOrderFront(sender)
        refreshFacts()
        model.read()
    }

    private func refreshFacts() {
        model.refreshPasteAccess()
        loginItem.refresh()
    }

    /// Settings may have changed a row while the welcome was behind it.
    func windowDidBecomeKey(_ notification: Notification) {
        refreshFacts()
        model.read()
    }
    func windowDidResignKey(_ notification: Notification) { shortcuts.cancelRecording() }

    func completeShortcutTrial() {
        if window?.isVisible == true, progress.isLast { close() }
    }
    /// Escape closes the welcome; the Help menu brings it back.
    override func cancelOperation(_ sender: Any?) { close() }

    /// A library chosen anywhere shows here too.
    func didSave(_ saved: SettingsResult) { model.confirmSaved(saved) }

    var libraryExtensions: [String] { model.saved?.libraryExtensions ?? [] }

    /// First run: no library is saved yet.
    static func isFirstRun(_ saved: SettingsResult) -> Bool { saved.libraries.isEmpty }

    func loadForReview() -> Bool { !model.busy && model.saved != nil }
}

/// While the shortcut recorder listens, every key in the window goes to it.
@MainActor
private final class WelcomeHostWindow: NSWindow {
    private let shortcuts: OpeningShortcuts

    init(shortcuts: OpeningShortcuts) {
        self.shortcuts = shortcuts
        super.init(contentRect: NSRect(x: 0, y: 0, width: CGFloat(LayoutTokens.welcomeWidth),
                                          height: CGFloat(LayoutTokens.welcomeHeight)),
                   styleMask: [.titled, .closable, .fullSizeContentView], backing: .buffered, defer: false)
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

/// Which step shows. Steps whose rows this Mac cannot offer keep their words.
@MainActor
final class WelcomeProgress: ObservableObject {
    @Published var index = 0
    let steps: [OnboardingStep]

    init(capabilities: SettingsCapabilities) {
        steps = SettingsDeclaration.onboarding.steps.map { step in
            OnboardingStep(id: step.id, line: step.line, rows: step.rows.filter(capabilities.supports), title: step.title)
        }
    }

    var step: OnboardingStep { steps[index] }
    var isLast: Bool { index == steps.count - 1 }

    func move(_ by: Int) { index = min(max(index + by, 0), steps.count - 1) }
}

private struct WelcomeView: View {
    @ObservedObject var progress: WelcomeProgress
    @ObservedObject var model: SettingsModel
    @ObservedObject var shortcuts: OpeningShortcuts
    let loginItem: LoginItem
    let libraries: LibrarySources
    let fixLibrary: (PickerFix) -> Void
    let perform: (SettingsAction) -> Void
    let done: () -> Void
    @Environment(\.colorScheme) private var colorScheme

    private var words: Onboarding { SettingsDeclaration.onboarding }

    var body: some View {
        let step = progress.step
        let rows = step.rows
        VStack(spacing: 0) {
            VStack(spacing: 10) {
                if let mark = NSImage(named: colorScheme == .dark ? "ibis-mark-on-dark-512" : "ibis-mark-512") {
                    Image(nsImage: mark).renderingMode(.original).resizable().scaledToFit()
                        .frame(height: 52).accessibilityHidden(true)
                }
                Text(SettingsDeclaration.text(step.title))
                    .font(.title.weight(.semibold))
                    .foregroundStyle(NativeInk.labelText)
                    .accessibilityAddTraits(.isHeader)
                Text(SettingsDeclaration.text(step.line))
                    .foregroundStyle(NativeInk.quietText)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .multilineTextAlignment(.center)
            .padding(.top, 36)
            .padding(.horizontal, 48)
            Form {
                if !progress.isLast, let problem = model.problem, model.saved == nil {
                    Section {
                        LabeledContent {
                            Button(PickerWords.text(.tryAgain)) { model.read() }
                        } label: {
                            Text(problem).foregroundStyle(NativeInk.labelText)
                        }
                    }
                } else if !progress.isLast && model.saved == nil {
                    ProgressView().controlSize(.small).frame(maxWidth: .infinity)
                } else if !rows.isEmpty {
                    Section {
                        ForEach(rows, id: \.id) { row in
                            SettingsRowView(row: row, model: model, shortcuts: shortcuts, loginItem: loginItem,
                                            libraries: libraries, fixLibrary: fixLibrary, welcomeAction: perform)
                        }
                    }
                }
            }
            .formStyle(.grouped)
            .scrollContentBackground(.hidden)
            .id(step.id)
            Divider()
            footer
        }
        .frame(width: CGFloat(LayoutTokens.welcomeWidth),
                                          height: CGFloat(LayoutTokens.welcomeHeight))
    }

    private var footer: some View {
        let count = progress.steps.count
        let place = SettingsDeclaration.text(words.progress, "\(progress.index + 1)")
            .replacingOccurrences(of: "{IBIS_COUNT}", with: "\(count)")
        return HStack(spacing: 12) {
            HStack(spacing: 6) {
                ForEach(0..<count, id: \.self) { index in
                    Circle()
                        .fill(index == progress.index ? Color.accentColor : Color.secondary.opacity(0.35))
                        .frame(width: 7, height: 7)
                }
            }
            .accessibilityHidden(true)
            Text(place).foregroundStyle(NativeInk.quietText)
            Spacer()
            if progress.index > 0 {
                Button(SettingsDeclaration.text(words.back)) { progress.move(-1) }
                    .keyboardShortcut(.leftArrow, modifiers: .command)
            }
            if progress.isLast {
                Button(SettingsDeclaration.text(words.done), action: done)
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
            } else {
                Button(SettingsDeclaration.text(words.next)) { progress.move(1) }
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
            }
        }
        .controlSize(.large)
        .padding(.horizontal, 20)
        .padding(.vertical, 14)
    }
}
