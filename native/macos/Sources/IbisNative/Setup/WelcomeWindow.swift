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
         updates: UpdateStatus?, useSource: @escaping (NSWindow, SettingsLibrarySourceId) -> Void,
         openLibrary: @escaping () -> Void, tryPractice: @escaping () -> Void,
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
            useSource: { [weak window] source in if let window { useSource(window, source) } },
            openLibrary: { [weak self] in self?.finish(); openLibrary() },
            practice: { [setup] in
                setup.practiceOpened = true
                tryPractice()
            },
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
        model.discoverLibrary()
    }

    private func finish() {
        close()
        setup.step = .library
    }

    var answersShortcut: Bool {
        window?.isKeyWindow == true && setup.step == .practice && !shortcuts.recording
    }

    func practiceOpened() { setup.practiceOpened = true }

    func practiceLanded(_ citation: String) -> Bool {
        guard window?.isVisible == true, setup.step == .practice else { return false }
        setup.landed = citation
        // Read once, as it lands: the finished sentence, which holds the citation.
        AccessibilityNotification.Announcement(setup.sentence(citation)).post()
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
    /// The chosen place whose setup was asked for, in place of the latest one.
    @Published var asked: WritingPlace?
    @Published var practiceOpened = false
    @Published var landed: String?
    var reviewAnchors: [PickerStore.Anchor: CGRect] = [:]

    func sentence(_ citation: String) -> String {
        SettingsDeclaration.text(SettingsDeclaration.onboarding.trySentence, citation)
    }
}

/// Four steps, each with something to read or watch on one side and its
/// controls on the other. The buttons stay outside what may scroll.
private struct WelcomeView: View {
    @ObservedObject var model: SettingsModel
    @ObservedObject var setup: WelcomeSetup
    @ObservedObject var shortcuts: OpeningShortcuts
    @ObservedObject var loginItem: LoginItem
    @ObservedObject var libraries: LibrarySources
    let useSource: (SettingsLibrarySourceId) -> Void
    let openLibrary: () -> Void
    let practice: () -> Void
    let finish: () -> Void
    let close: () -> Void
    @FocusState private var focusedRow: SettingsRowId?
    @State private var showsMoves = false

    private var declaration: Onboarding { SettingsDeclaration.onboarding }
    private var steps: [OnboardingStep] { declaration.steps }
    private var index: Int { steps.firstIndex { $0.id == setup.step } ?? 0 }
    private var current: OnboardingStep { steps[index] }
    private var practised: Bool { setup.step == .practice && setup.landed != nil }
    private var locked: Bool { model.busy || libraries.isReplacing }

    private func text(_ id: String, _ value: String? = nil) -> String {
        SettingsDeclaration.text(id, value)
    }

    var body: some View {
        VStack(spacing: DesignTokens.gapRelated) {
            HStack {
                Text(text("onboarding-progress", "\(index + 1)")
                    .replacingOccurrences(of: "{IBIS_COUNT}", with: "\(steps.count)"))
                    .foregroundStyle(.secondary)
                Spacer()
                Button(text("onboarding-card-close"), action: close)
                    .keyboardShortcut(.cancelAction)
            }
            // Both sides start at the top, so the title stays on Continue and a control
            // stays under the pointer when choosing it shows more below.
            HStack(alignment: .top, spacing: DesignTokens.gapPage) {
                // Only text sizes too large for the window make either side scroll.
                ScrollView {
                    beside.frame(maxWidth: .infinity, alignment: .leading)
                }
                .scrollBounceBehavior(.basedOnSize)
                .containerRelativeFrame(.horizontal) { width, _ in width * CGFloat(LayoutTokens.welcomeSidePercent) / 100 }
                ViewThatFits(in: .vertical) {
                    form.fixedSize(horizontal: false, vertical: true)
                    form
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                .padding(-Self.formMargin)
            }
            .padding(.top, DesignTokens.gapPage)
            .id(setup.step)
            navigation
        }
        .padding(.horizontal, DesignTokens.gapPage)
        .dynamicTypeSize((model.saved?.preferences.textSize ?? .default).dynamicTypeSize)
        .onPreferenceChange(AnchorFrames.self) { setup.reviewAnchors = $0 }
    }

    /// What a grouped form keeps free around its cards, so they can line up with the buttons and the other side.
    private static let formMargin: CGFloat = 20
    private static let mark = CGFloat(LayoutTokens.welcomeMark)

    private var form: some View {
        Form { controls }
            .formStyle(.grouped)
            .scrollBounceBehavior(.basedOnSize)
            .scrollContentBackground(.hidden)
    }

    private var beside: some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapGroup) {
            hero.frame(width: Self.mark, height: Self.mark).accessibilityHidden(true)
            ZStack(alignment: .topLeading) {
                heading(done: practised)
                // The first citation changes these words, and the steps below keep their place.
                if setup.step == .practice { heading(done: !practised).hidden() }
            }
            switch setup.step {
            case .library: using
            case .practice: trySteps
            case .writing: preview
            case .settings: citing
            }
            if let problem = model.problem ?? libraries.replacementMessage {
                SettingsWarning(message: problem)
            }
        }
        .fixedSize(horizontal: false, vertical: true)
    }

    private func heading(done: Bool) -> some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapGroup) {
            Text(text(done ? declaration.tryDoneTitle : current.title)).font(.title).bold().accessibilityAddTraits(.isHeader)
            Text(text(done ? declaration.tryDone : current.line)).foregroundStyle(supportingInk)
        }
    }

    @ViewBuilder private var controls: some View {
        switch setup.step {
        case .library: choices
        case .practice: practiceControls.onAppear { shortcuts.enableRegistration() }
        case .writing: writing
        case .settings: recommended
        }
    }

    @ViewBuilder private var hero: some View {
        switch setup.step {
        // The image keeps a tenth free on every side; the bird itself fills the frame.
        case .library: MacBrandMark(size: Self.mark / 0.8)
        case .practice: symbol("text.append")
        case .writing: symbol("doc.text")
        case .settings: symbol("slider.horizontal.3")
        }
    }

    private func symbol(_ name: String) -> some View {
        Image(systemName: name)
            .resizable().scaledToFit()
            .foregroundStyle(.tint)
            .frame(width: Self.mark, height: Self.mark, alignment: .top)
    }

    private var navigation: some View {
        // Practice goes forward by practising, and an empty library by filling it.
        let practising = setup.step == .practice
        let pending = practising && setup.landed == nil
        let last = setup.step == .settings
        let empty = last && model.saved?.firstRun == true
        let onward = pending ? declaration.tryOpen : empty ? declaration.firstPaper : current.next
        let other = practising && !pending ? declaration.tryAgain : empty ? current.next : current.other
        return HStack {
            Button(text("onboarding-back")) { setup.step = steps[index - 1].id }
                .disabled(index == 0)
            Spacer()
            if let other {
                Button(text(other)) {
                    if empty { finish() }
                    else if last { openLibrary() }
                    else if practising, !pending { practice() }
                    else { setup.step = steps[index + 1].id }
                }
            }
            Button(text(onward)) {
                if pending { practice() }
                else if empty { openLibrary() }
                else if last { finish() }
                else { setup.step = steps[index + 1].id }
            }
            .buttonStyle(.borderedProminent)
            .keyboardShortcut(.defaultAction)
            .disabled(locked)
            .anchor(.systemButton, if: ReviewState.requested != nil)
        }
        .padding(.vertical, DesignTokens.gapGroup)
    }

    // MARK: The library

    /// The library in use, which starts as My Library.
    private var using: some View {
        let saved = libraries.saved
        return card {
            Text(text(declaration.libraryTitle)).macTextStyle(.callout).foregroundStyle(supportingInk)
            Label(saved?.name ?? text(declaration.libraryName), systemImage: "checkmark.circle.fill")
                .fontWeight(.medium)
            Text(saved?.status ?? text(declaration.libraryReady))
                .macTextStyle(.callout).foregroundStyle(supportingInk)
        }
        .help(saved?.file ?? "")
        .accessibilityElement(children: .combine)
        .onChange(of: saved?.name) {
            // The choices follow the library in use.
            model.discoverLibrary()
            let status = [saved?.name ?? text(declaration.libraryName), saved?.status ?? text(declaration.libraryReady)]
            AccessibilityNotification.Announcement(status.joined(separator: ". ")).post()
        }
    }

    private var choices: some View {
        Section(text(declaration.choicesTitle)) {
            // A Zotero found here goes before the files found here.
            sources { $0.first }
            FoundLibraryRows(model: model, libraries: libraries, limit: declaration.foundLimit)
            sources { !$0.first }
        }
        .disabled(locked)
    }

    private func sources(where shown: (SettingsLibrarySource) -> Bool) -> some View {
        ForEach(model.librarySources.filter(shown), id: \.id) { source in
            Button { useSource(source.id) } label: {
                LabeledContent {
                    Image(systemName: "chevron.forward").foregroundStyle(.tertiary).accessibilityHidden(true)
                } label: {
                    Text(source.label)
                    Text(source.line)
                }
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
        }
    }

    // MARK: Practice

    private var trySteps: some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapGroup) {
            ForEach(declaration.trySteps.indices, id: \.self) { step in
                let done = setup.landed != nil || (step == 0 && setup.practiceOpened)
                Label {
                    Text(text(declaration.trySteps[step].title, declaration.trySteps[step].key ?? ""))
                } icon: {
                    Image(systemName: done ? "checkmark.circle.fill" : "\(step + 1).circle")
                        .foregroundStyle(done ? AnyShapeStyle(.green) : AnyShapeStyle(.secondary))
                        .contentTransition(.symbolEffect(.replace))
                }
                .accessibilityValue(done ? PickerWords.text(.done) : "")
            }
        }
        .animation(.default, value: setup.landed)
    }

    @ViewBuilder private var practiceControls: some View {
        Section { sentence(setup.landed) }
        if setup.landed != nil {
            Section {
                VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
                    // A disclosure group ignores VoiceOver's press here; a button does not.
                    Button { showsMoves.toggle() } label: {
                        HStack {
                            Text(text(declaration.movesTitle))
                            Spacer()
                            Image(systemName: showsMoves ? "chevron.up" : "chevron.down")
                                .foregroundStyle(.secondary).accessibilityHidden(true)
                        }
                        .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                    if showsMoves { ForEach(declaration.moves, id: \.self, content: move) }
                }
            }
        }
    }

    private func move(_ tip: OnboardingTip) -> some View {
        HStack {
            VStack(alignment: .leading) {
                Text(text(tip.title))
                Text(text(tip.line)).macTextStyle(.callout).foregroundStyle(supportingInk)
            }
            Spacer()
            if let keys = tip.keys { PickerKeycap(glyph: keys) }
        }
        .accessibilityElement(children: .combine)
    }

    /// A line of someone's document. The accent marks what Ibis puts in.
    private func sentence(_ citation: String?) -> some View {
        let parts = text(declaration.trySentence).components(separatedBy: "{IBIS_VALUE}")
        return Group {
            if let citation {
                // Japanese may end a line after the bracket; a word joiner keeps it with the name.
                let cited = Text(citation.replacing("(", with: "(\u{2060}")).foregroundStyle(.tint)
                Text("\(Text(parts[0]))\(cited)\(Text(parts.last ?? ""))")
            } else {
                // Nothing between the words and the dots, so they never sit alone on a line.
                Text(parts[0].trimmingCharacters(in: CharacterSet(charactersIn: " \u{2068}")) + "\u{2026}")
            }
        }
        .font(.title3)
        .textSelection(.enabled)
        .padding(.vertical, DesignTokens.gapRelated)
    }

    // MARK: Where you write

    /// The place asked for, the latest one chosen, or the one that needs nothing.
    private var shownPlace: OnboardingWriting? {
        declaration.writing.first { $0.id == setup.asked ?? setup.places.last } ?? declaration.writing.last
    }

    @ViewBuilder private var preview: some View {
        if let place = shownPlace {
            card {
                Text(text(declaration.previewTitle)).macTextStyle(.callout).foregroundStyle(supportingInk)
                sentence(place.example)
            }
            Text(text(place.line)).foregroundStyle(supportingInk)
        }
    }

    @ViewBuilder private var writing: some View {
        Section {
            ForEach(declaration.writing, id: \.id) { place in
                HStack {
                    Toggle(text(place.title), isOn: Binding(get: { setup.places.contains(place.id) }, set: { enabled in
                        var places = setup.places.filter { $0 != place.id }
                        if enabled { places.append(place.id) }
                        model.apply(.chooseWritingPlaces(places: places)) {
                            setup.places = places
                            setup.asked = nil
                        }
                    }))
                    .toggleStyle(.checkbox)
                    Spacer()
                    if setup.places.contains(place.id), !place.setup.isEmpty, shownPlace?.id != place.id {
                        Button(text(declaration.writingSetUp)) { setup.asked = place.id }
                            .controlSize(.small)
                            .accessibilityLabel("\(text(declaration.writingSetUp)), \(text(place.title))")
                    }
                }
            }
        }
        .disabled(model.busy)
        if let place = shownPlace, setup.places.contains(place.id), !place.setup.isEmpty {
            Section { ForEach(place.setup, id: \.id) { row in settingsRow(row) } }
        }
    }

    // MARK: The settings most people keep

    private var recommendedOff: [SettingsRow] {
        declaration.recommended.rows.filter { row in
            if case let .preference(key) = row.binding { return model.preference(key)?.isOn != true }
            return !loginItem.status.isOn
        }
    }

    /// Open at Login while macOS keeps it off, so the switch cannot turn it on.
    private func refuses(_ row: SettingsRow) -> Bool {
        row.binding == .native(key: .loginItem) && (loginItem.refused || !loginItem.status.canToggle)
    }

    @ViewBuilder private var recommended: some View {
        let declared = declaration.recommended
        let off = recommendedOff.filter { !refuses($0) }
        let refused = recommendedOff.filter(refuses)
        let line = off.isEmpty ? (refused.isEmpty ? text(declared.allOn) : text(declared.except, names(refused)))
            : text(declared.turnsOn, names(off))
        Section {
            Toggle(isOn: Binding(get: { off.isEmpty }, set: recommend)) {
                Text(text(declared.title))
                Text(line)
            }
            .toggleStyle(.switch)
            .accessibilityLabel(text(declared.title))
            .disabled(model.busy)
        }
        Section { ForEach(declared.rows, id: \.id) { row in settingsRow(row) } }
    }

    private func names(_ rows: [SettingsRow]) -> String {
        rows.map { text($0.label) }.formatted(.list(type: .and, width: .narrow))
    }

    /// macOS holds Open at Login, so the engine's answer about it goes there.
    private func recommend(_ on: Bool) {
        model.apply(.useRecommended(login: loginItem.status.isOn, on: on)) {
            if let login = model.saved?.recommendedLogin, loginItem.status.canToggle, login != loginItem.status.isOn {
                loginItem.setEnabled(login)
            }
        }
    }

    @ViewBuilder private var citing: some View {
        let shortcut = shortcuts.registrationIssue == nil ? shortcuts.active?.label : nil
        Text(shortcut.map { text(declaration.cite, $0) } ?? text(declaration.citeUnset))
            .font(.headline)
        card { settingsRow(declaration.shortcut) }
        Text(text(declaration.home)).foregroundStyle(supportingInk)
    }

    private func card(@ViewBuilder _ content: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapTight, content: content)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(DesignTokens.gapGroup)
            .background(.quinary, in: .rect(cornerRadius: DesignTokens.radiusCard, style: .continuous))
    }

    private func settingsRow(_ row: SettingsRow) -> some View {
        SettingsRowView(row: row, model: model, shortcuts: shortcuts, loginItem: loginItem,
                        libraries: libraries, reloadLibrary: {}, focus: $focusedRow, offersReset: false)
    }
}
