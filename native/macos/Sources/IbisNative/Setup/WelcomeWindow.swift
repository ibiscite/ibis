import AppKit
import SwiftUI

@MainActor
final class WelcomeWindow: NSWindowController, NSWindowDelegate {
    private let model: SettingsModel
    private let shortcuts: OpeningShortcuts
    private let loginItem: LoginItem
    private var needsDiscovery = true
    let setup = WelcomeSetup()

    init(engine: EngineClient, shortcuts: OpeningShortcuts, loginItem: LoginItem, libraries: LibrarySources,
         updates: UpdateStatus?, useSource: @escaping (NSWindow, SettingsLibrarySourceId) -> Void,
         openSettings: @escaping (SettingsPane) -> Void = { _ in },
         tryPractice: @escaping () -> Void,
         applied: @escaping (SettingsResult) -> Void) {
        let model = SettingsModel(engine: engine, libraries: libraries, updates: updates) { [weak shortcuts] saved in
            shortcuts?.restore(saved.shortcut, firstRun: saved.firstRun, keys: saved.keys)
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
            useSource: { [weak window] source in if let window { useSource(window, source) } },
            openSettings: openSettings, practice: tryPractice,
            finish: { [weak self] in self?.finish() },
            close: { [weak self] in self?.close() }
        ))
        host.sizingOptions = []
        window.keepSize(showing: host)
    }

    required init?(coder: NSCoder) { nil }

    override func showWindow(_ sender: Any?) {
        // Closing keeps the step and what was done there; only finishing starts over.
        if window?.isVisible != true { window?.center() }
        super.showWindow(sender)
        window?.makeKeyAndOrderFront(sender)
        refreshFacts()
    }

    private func finish() {
        close()
        setup.reset()
    }

    var answersShortcut: Bool {
        window?.isKeyWindow == true && setup.step == .practice && !shortcuts.recording
    }

    func practiceProgress(_ progress: PracticeProgress) {
        guard window?.isVisible == true, setup.step == .practice else { return }
        setup.record(progress)
    }

    func practiceLanded(_ citation: String) -> Bool {
        guard window?.isVisible == true, setup.step == .practice else { return false }
        setup.landed = citation
        // Read once, as it lands: the finished sentence, which holds the citation.
        AccessibilityNotification.Announcement(setup.sentence(citation)).post()
        return true
    }

    func showStepForReview(_ step: OnboardingStepId) {
        setup.step = step
    }

    func recordShortcut() { shortcuts.beginRecording() }

    /// Also as the window opens: behind another app it never becomes key.
    private func refreshFacts() {
        loginItem.refresh()
        model.read()
        // Discovery omits the chosen file. Keep this list until the window closes.
        if needsDiscovery {
            needsDiscovery = false
            model.discoverLibrary(includeFoundFiles: window?.isVisible == true)
        }
    }

    func windowDidBecomeKey(_ notification: Notification) { refreshFacts() }

    /// Skipping the practice page must not leave the shortcut off.
    func windowWillClose(_ notification: Notification) {
        needsDiscovery = true
        shortcuts.enableRegistration()
    }

    func windowDidResignKey(_ notification: Notification) { shortcuts.cancelRecording() }
    override func cancelOperation(_ sender: Any?) { close() }
    func didSave(_ saved: SettingsResult) { model.confirmSaved(saved) }
    func settingsChanged(_ saved: SettingsResult) { model.settingsChanged(saved) }

    var libraryExtensions: [String] { model.saved?.libraryExtensions ?? [] }
    func loadForReview() -> Bool { !model.busy && model.saved != nil && !model.librarySources.isEmpty }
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
        contentMinSize = NSSize(width: CGFloat(LayoutTokens.settingsMinWidth), height: CGFloat(LayoutTokens.settingsMinHeight))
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
final class WelcomeSetup: ObservableObject {
    @Published var step = OnboardingStepId.library
    @Published private(set) var progress: Set<PracticeProgress> = []
    @Published var landed: String?

    func record(_ event: PracticeProgress) {
        if event == .opened {
            progress.removeAll()
            landed = nil
        }
        progress.insert(event)
    }

    func reset() {
        step = .library
        progress.removeAll()
        landed = nil
    }

    var reviewAnchors: [PickerStore.Anchor: CGRect] = [:]

    func sentence(_ citation: String) -> String {
        SettingsDeclaration.text(SettingsDeclaration.onboarding.trySentence, citation)
    }
}

private struct WelcomeView: View {
    @ObservedObject var model: SettingsModel
    @ObservedObject var setup: WelcomeSetup
    @ObservedObject var shortcuts: OpeningShortcuts
    @ObservedObject var loginItem: LoginItem
    @ObservedObject var libraries: LibrarySources
    let useSource: (SettingsLibrarySourceId) -> Void
    let openSettings: (SettingsPane) -> Void
    let practice: () -> Void
    let finish: () -> Void
    let close: () -> Void
    @FocusState private var focusedRow: SettingsRowId?
    @State private var showsMore = false
    @State private var showInk = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.colorScheme) private var scheme

    private var declaration: Onboarding { SettingsDeclaration.onboarding }
    private var library: Bool { setup.step == .library }
    private var page: OnboardingStep { declaration.pages[library ? 0 : 1] }
    private var landed: Bool { !library && setup.landed != nil }
    private var current: OnboardingStep { landed ? declaration.landed : page }

    private func text(_ id: String) -> String { SettingsDeclaration.text(id) }

    var body: some View {
        VStack(spacing: 0) {
            ScrollView {
                VStack(alignment: .leading, spacing: DesignTokens.gapGroup) {
                    header
                    if library { choices }
                    else { practicePage.onAppear { shortcuts.enableRegistration() } }
                    if let problem = model.problem ?? libraries.replacementMessage {
                        SettingsWarning(message: problem)
                    }
                }
                .fixedSize(horizontal: false, vertical: true)
                .padding(.vertical, DesignTokens.gapRelated)
            }
            .scrollBounceBehavior(.basedOnSize)
            .id(setup.step)
            navigation
        }
        .ignoresSafeArea(.container, edges: .top)
        .frame(maxWidth: CGFloat(declaration.columnWidth))
        .padding(.horizontal, DesignTokens.gapPage)
        .dynamicTypeSize((model.saved?.preferences.textSize ?? .default).dynamicTypeSize)
        .onExitCommand(perform: close)
        .onPreferenceChange(AnchorFrames.self) { setup.reviewAnchors = $0 }
    }

    private var header: some View {
        let size = CGFloat(declaration.birdSize)
        return VStack(spacing: DesignTokens.gapTight) {
            // The mark has a tenth of clear space on each side.
            Color.clear.frame(height: size).overlay {
                if library { MacBrandMark(size: size / 0.8).accessibilityHidden(true) }
            }
            ZStack(alignment: .top) {
                heading(current)
                if !library { heading(landed ? page : declaration.landed).hidden() }
            }
        }
        .multilineTextAlignment(.center)
        .frame(maxWidth: .infinity)
    }

    private func heading(_ step: OnboardingStep) -> some View {
        VStack(spacing: DesignTokens.gapTight) {
            Text(text(step.title)).font(.largeTitle.bold()).accessibilityAddTraits(.isHeader)
            Text(text(step.line)).foregroundStyle(supportingInk)
        }
    }

    private var navigation: some View {
        HStack {
            if !library {
                Button(text(declaration.back)) { setup.step = declaration.pages[0].id }
            }
            Spacer()
            if let other = current.other {
                Button(text(other)) {
                    if library { close() }
                    else if landed { practice() }
                    else { finish() }
                }
            }
            Button(text(current.next)) {
                if library { setup.step = declaration.pages[1].id }
                else if landed { finish() }
                else { practice() }
            }
            .buttonStyle(.borderedProminent)
            .keyboardShortcut(.defaultAction)
            .anchor(.systemButton, if: ReviewState.requested != nil)
        }
        .padding(.vertical, DesignTokens.gapGroup)
    }

    // MARK: References

    private var otherSources: [SettingsLibrarySource] {
        model.librarySources.filter { declaration.secondarySources.contains($0.id) }
    }

    /// Zotero and a library from elsewhere each take a found file's place, so the page never scrolls.
    private var foundPlaces: Int {
        max(0, declaration.foundLimit - model.librarySources.count(where: \.first))
    }

    private var unmatched: SettingsLibrary? {
        guard let saved = libraries.saved else { return nil }
        if let file = saved.file {
            if model.foundLibraries.prefix(foundPlaces).contains(where: { $0.file == file }) { return nil }
        } else if model.librarySources.contains(where: { $0.id == .zotero }) { return nil }
        return saved
    }

    private var choices: some View {
        let limit = max(0, foundPlaces - (unmatched == nil ? 0 : 1))
        return VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
            sectionTitle(declaration.choicesTitle)
            GroupBox {
                VStack(spacing: 0) {
                    if let saved = unmatched {
                        HStack {
                            Text(saved.name).fontWeight(.medium)
                            Spacer()
                            Text(saved.status).macTextStyle(.callout)
                            Image(systemName: "checkmark.circle.fill").foregroundStyle(.tint)
                        }
                        .padding(.vertical, DesignTokens.gapRelated)
                        .accessibilityElement(children: .combine)
                        .accessibilityAddTraits(.isSelected)
                        .overlay(alignment: .bottom) { Divider() }
                    }
                    sources(model.librarySources.filter(\.first))
                    FoundLibraryRows(model: model, libraries: libraries, welcomeRange: 0..<limit)
                    sources(model.librarySources.filter { !$0.first && !declaration.secondarySources.contains($0.id) })
                    if !otherSources.isEmpty || model.foundLibraries.count > limit {
                        moreSources(from: limit)
                    }
                }
                .padding(.horizontal, DesignTokens.gapTight)
            }
            .disabled(model.busy || libraries.isReplacing)
        }
    }

    private func moreSources(from limit: Int) -> some View {
        Button { showsMore = true } label: {
            HStack {
                Text(text(declaration.moreSources))
                Spacer()
                Image(systemName: "chevron.forward").foregroundStyle(.tertiary)
            }
            .padding(.vertical, DesignTokens.gapRelated)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .popover(isPresented: $showsMore) {
            ViewThatFits(in: .vertical) {
                extraRows(from: limit).fixedSize(horizontal: false, vertical: true)
                ScrollView { extraRows(from: limit) }
            }
            .frame(width: 400)
            .frame(maxHeight: 300)
        }
    }

    private func extraRows(from limit: Int) -> some View {
        VStack(spacing: 0) {
            FoundLibraryRows(model: model, libraries: libraries, welcomeRange: limit..<Int.max) {
                showsMore = false
            }
            sources(otherSources)
        }
        .padding(DesignTokens.gapGroup)
    }

    private func sources(_ rows: [SettingsLibrarySource]) -> some View {
        ForEach(rows, id: \.id) { source in
            let selected = source.id == .zotero && libraries.saved?.file == nil
            WelcomeSourceRow(title: source.label, line: source.line, selected: selected ? libraries.saved : nil) {
                showsMore = false
                useSource(source.id)
            }
        }
    }

    // MARK: Practice

    private var practicePage: some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapGroup) {
            paper
            ZStack(alignment: .leading) {
                instructions.opacity(landed ? 0 : 1).accessibilityHidden(landed)
                moves.opacity(landed ? 1 : 0).accessibilityHidden(!landed)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                sectionTitle(declaration.beforeWriting)
                GroupBox {
                    VStack(spacing: DesignTokens.gapTight) {
                        settingsRow(declaration.shortcut)
                        Divider()
                        settingsRow(declaration.login)
                        Divider()
                        // Integration status describes add-ins, not which editors are installed.
                        Button { openSettings(declaration.editorsPage) } label: {
                            HStack {
                                Text(text(declaration.editorsLabel))
                                Spacer()
                                Image(systemName: "chevron.forward").foregroundStyle(.tertiary)
                            }
                            .contentShape(.rect)
                        }
                        .buttonStyle(.plain)
                    }
                    .padding(DesignTokens.gapTight)
                }
            }
        }
    }

    private var paper: some View {
        let parts = text(declaration.trySentence).components(separatedBy: "{IBIS_VALUE}")
        let prefix = parts[0].trimmingCharacters(in: CharacterSet(charactersIn: " \u{2068}"))
        return Group {
            if let citation = setup.landed {
                let ink = reduceMotion || showInk ? Color.accentColor : Color.clear
                let cited = Text(citation.replacing("(", with: "(\u{2060}")).foregroundStyle(ink)
                Text("\(Text(parts[0]))\(cited)\(Text(parts.last ?? ""))")
                    .onAppear {
                        if !reduceMotion { withAnimation(.easeOut(duration: 0.18)) { showInk = true } }
                    }
                    .onDisappear { showInk = false }
            } else {
                Text("\(prefix)\(Text("|").foregroundStyle(Color.accentColor))")
                    .accessibilityLabel(prefix)
            }
        }
        .font(.system(.title3, design: .serif))
        .textSelection(.enabled)
        .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
        .padding(.horizontal, DesignTokens.gapPage)
        .padding(.vertical, DesignTokens.gapRelated)
        .background(scheme == .dark ? Color(nsColor: .controlBackgroundColor) : .white,
                    in: .rect(cornerRadius: DesignTokens.radiusCard))
        .shadow(color: .black.opacity(0.08), radius: 3, y: 1)
    }

    private var instructions: some View {
        let shortcut = shortcuts.active?.label
        return VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
            ForEach(declaration.instructions.indices, id: \.self) { index in
                let item = declaration.instructions[index]
                let key = item.key ?? shortcut ?? text(page.next)
                let done = setup.progress.contains(item.event)
                HStack {
                    Image(systemName: done ? "checkmark.circle.fill" : "\(index + 1).circle")
                        .foregroundStyle(done ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
                    Text(text(item.title))
                    PickerKeycap(glyph: key)
                }
                .accessibilityElement(children: .combine)
                .accessibilityLabel("\(text(item.title)) \(key)")
                .accessibilityValue(done ? PickerWords.text(.done) : "")
            }
        }
    }

    private var moves: some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
            ForEach(declaration.nextMoves, id: \.command) { tip in
                let binding = model.saved?.keys.first { $0.command == tip.command }
                let key = PickerActionKey(binding?.keys.first)?.glyph ?? tip.keys ?? ""
                HStack {
                    Text(text(tip.title))
                    PickerKeycap(glyph: key)
                }
                .accessibilityElement(children: .combine)
                .accessibilityLabel("\(text(tip.title)) \(key)")
            }
        }
    }

    private func sectionTitle(_ id: String) -> some View {
        Text(text(id)).font(.headline).accessibilityAddTraits(.isHeader)
    }

    private func settingsRow(_ row: SettingsRow) -> some View {
        SettingsRowView(row: row, model: model, shortcuts: shortcuts, loginItem: loginItem,
                        libraries: libraries, reloadLibrary: {}, focus: $focusedRow, offersReset: false)
    }
}
