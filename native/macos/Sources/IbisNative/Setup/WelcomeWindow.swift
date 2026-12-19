import AppKit
import CIbisNative
import SwiftUI
import UniformTypeIdentifiers

/// Welcome: the engine's seven pages in three parts, the same on every
/// system. Set up (hello, library), practice (one citation in the real picker
/// over sample papers, then a few more moves) and make it yours (where you
/// write, everyday settings, ready). Closing at any page leaves a working
/// Ibis; Help › Welcome to Ibis opens it again. Paste access is asked at the
/// first paste into another app, not here.
@MainActor
final class WelcomeWindow: NSWindowController, NSWindowDelegate {
    private let model: SettingsModel
    private let shortcuts: OpeningShortcuts
    private let loginItem: LoginItem
    private let setup: WelcomeSetup

    init(engine: EngineClient, shortcuts: OpeningShortcuts, loginItem: LoginItem, libraries: LibrarySources,
         updates: UpdateStatus?, chooseLibrary: @escaping (NSWindow, URL?) -> Void,
         zoteroWeb: @escaping () -> Void,
         tryPractice: @escaping () -> Void,
         applied: @escaping (SettingsResult) -> Void) {
        let setup = WelcomeSetup()
        self.setup = setup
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
            zoteroWeb: zoteroWeb,
            create: { [weak window, setup] in
                guard let window else { return }
                let panel = NSSavePanel()
                panel.allowedContentTypes = [UTType(filenameExtension: "bib") ?? .plainText]
                panel.nameFieldStringValue = SettingsDeclaration.text("settings-welcome-filename")
                panel.beginSheetModal(for: window) { response in
                    if response == .OK, let file = panel.url {
                        model.apply(.createFile(file: file.path)) { setup.sample = false }
                    }
                }
            },
            practice: { [setup] in
                setup.landed = nil
                setup.opened = true
                tryPractice()
            },
            finish: { [weak self] in self?.close() }
        ))
    }

    required init?(coder: NSCoder) { nil }

    override func showWindow(_ sender: Any?) {
        if window?.isVisible != true {
            setup.step = .hello
            setup.landed = nil
            setup.opened = false
            window?.center()
        }
        super.showWindow(sender)
        window?.makeKeyAndOrderFront(sender)
        refreshFacts()
        model.discoverLibrary()
    }

    /// On the practice pages the opening shortcut opens the practice picker, so
    /// the first press of the real key ends in Welcome, not in another app.
    var answersShortcut: Bool {
        window?.isVisible == true && (setup.step == .practice || setup.step == .moves) && !shortcuts.recording
    }

    /// The practice picker opened from the shortcut: the first step ticks.
    func practiceOpened() { setup.opened = true }

    /// The practice citation lands in the first citation's sentence. False when
    /// Welcome isn't on a practice page, so a practice from elsewhere stays in the picker.
    func practiceLanded(_ citation: String) -> Bool {
        guard window?.isVisible == true, setup.step == .practice || setup.step == .moves else { return false }
        setup.landed = citation
        return true
    }

    /// The library step with Zotero found and the sample chosen, so the review shows both rows' marks.
    func selectSampleForReview() {
        model.zoteroPresence = .available
        setup.sample = true
        showStepForReview(.library)
    }
    /// Pages after the first show the places the writing capture chose.
    func showStepForReview(_ step: OnboardingStepId) {
        if step != .hello { setup.places = Self.reviewPlaces }
        setup.step = step
    }
    /// LaTeX first, then Word: the page shows two chosen places and, when asked, the Office row.
    func chooseWritingForReview(office: Bool = false) {
        setup.reviewOffice = office
        showStepForReview(.writing)
    }
    /// The Try it page after the citation landed, with an invented sample citation.
    func showLandedForReview() {
        showStepForReview(.practice)
        setup.landed = "(Shannon, 1948)"
    }
    private static let reviewPlaces: [WritingPlace] = [.latex, .word]
    func recordShortcut() { shortcuts.beginRecording() }

    private func refreshFacts() {
        loginItem.refresh()
        model.read()
        // Obsidian's own list only: the vaults themselves are read on the writing page.
        ObsidianPane.shared.look()
    }

    func windowDidBecomeKey(_ notification: Notification) { refreshFacts() }
    func windowDidResignKey(_ notification: Notification) { shortcuts.cancelRecording() }
    override func cancelOperation(_ sender: Any?) { close() }
    func didSave(_ saved: SettingsResult) {
        model.confirmSaved(saved)
        if !saved.libraries.isEmpty { setup.sample = false }
    }

    var libraryExtensions: [String] { model.saved?.libraryExtensions ?? [] }
    static func isFirstRun(_ saved: SettingsResult) -> Bool { saved.libraries.isEmpty }
    func loadForReview() -> Bool { !model.busy && model.saved != nil }
    /// Every chosen row's check counts as one selection, so several checks are all pictures.
    var reviewAnchors: [PickerStore.Anchor: CGRect] {
        setup.reviewAnchors.merging(setup.checks.map { [.welcomeSelection: $0] } ?? [:]) { $1 }
    }
}

@MainActor
private final class WelcomeHostWindow: NSWindow {
    private let shortcuts: OpeningShortcuts

    init(shortcuts: OpeningShortcuts) {
        self.shortcuts = shortcuts
        super.init(contentRect: NSRect(origin: .zero, size: MacLayout.welcomeSize),
                   styleMask: [.titled, .closable, .miniaturizable, .fullSizeContentView],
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
    @Published var sample = false
    /// Use Zotero was pressed; while the engine opens the library its row says so.
    @Published var openingZotero = false
    @Published var step = OnboardingStepId.hello
    /// Where the person writes, in the order chosen.
    @Published var places: [WritingPlace] = []
    /// The practice picker opened from Welcome: the first step ticks.
    @Published var opened = false
    /// The practice citation, once it has landed on the first citation's page.
    @Published var landed: String?
    /// A review capture of the writing page shows the Office row on a Mac without Office too.
    @Published var reviewOffice = false
    var reviewAnchors: [PickerStore.Anchor: CGRect] = [:]
    var checks: CGRect?
}

/// The chosen rows' checks, together: Welcome's review reads them as pictures.
private struct WelcomeChecks: PreferenceKey {
    static let defaultValue: CGRect? = nil
    static func reduce(value: inout CGRect?, nextValue: () -> CGRect?) {
        guard let next = nextValue() else { return }
        value = value.map { $0.union(next) } ?? next
    }
}

private struct WelcomeView: View {
    @ObservedObject var model: SettingsModel
    @ObservedObject var setup: WelcomeSetup
    @ObservedObject var shortcuts: OpeningShortcuts
    @ObservedObject var loginItem: LoginItem
    @ObservedObject var libraries: LibrarySources
    @ObservedObject private var word = WordPane.shared
    @ObservedObject private var obsidian = ObsidianPane.shared
    let choose: () -> Void
    let zoteroWeb: () -> Void
    let create: () -> Void
    let practice: () -> Void
    let finish: () -> Void
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @FocusState private var focusedRow: SettingsRowId?

    private var declaration: Onboarding { SettingsDeclaration.onboarding }
    private var text: (String) -> String { SettingsDeclaration.text }
    /// The engine is still opening Zotero after Use Zotero was pressed.
    private var openingZotero: Bool { setup.openingZotero && model.busy }

    private var mayContinue: Bool { !model.busy && !libraries.isReplacing }

    /// The engine's pages, in its order.
    private var steps: [OnboardingStepId] { declaration.steps.map(\.id) }
    private var index: Int { steps.firstIndex(of: setup.step) ?? 0 }
    private var isLast: Bool { index == steps.count - 1 }
    private func words(_ step: OnboardingStepId) -> OnboardingStep? { declaration.steps.first { $0.id == step } }
    private var current: OnboardingStep? { words(setup.step) }

    /// The Office row shows when a chosen place brings it and an Office app is installed.
    private var showsOffice: Bool {
        setup.reviewOffice
            || (!Self.officeApps.isEmpty && declaration.writing.contains { $0.office && setup.places.contains($0.id) })
    }

    /// Every page is two columns in a fixed window over a soft wash of the
    /// bird's colour: the left one teaches (illustration, title, one line and
    /// what to know), the right one sets something up or lets the person try
    /// it. The parts' names sit above, Back and Continue below. Pages trade
    /// places with a short blur; nothing scrolls, and the window grows taller
    /// only when larger text needs it.
    var body: some View {
        VStack(spacing: 0) {
            parts
            page
                .id(setup.step)
                .transition(reduceMotion ? AnyTransition.opacity : AnyTransition(BlurReplaceTransition(configuration: .downUp)))
            navigation
        }
        // The engine's size; larger text grows it taller rather than clip a page.
        .frame(width: MacLayout.welcomeSize.width)
        .frame(minHeight: MacLayout.welcomeSize.height)
        .fixedSize(horizontal: false, vertical: true)
        .background(alignment: .top) {
            LinearGradient(colors: [MacLayout.welcomeWash, .clear], startPoint: .top, endPoint: .center)
                .ignoresSafeArea()
        }
        .dynamicTypeSize((model.saved?.preferences.textSize ?? .default).dynamicTypeSize)
        .onPreferenceChange(AnchorFrames.self) { setup.reviewAnchors = $0 }
        .onPreferenceChange(WelcomeChecks.self) { setup.checks = $0 }
        .onChange(of: model.busy) { _, busy in if !busy { setup.openingZotero = false } }
    }

    private func go(to step: OnboardingStepId) {
        // Leaving the places page forward saves what they set; review captures save nothing.
        let forward = (steps.firstIndex(of: step) ?? 0) > index
        if setup.step == .writing, forward, ReviewState.requested == nil {
            model.apply(.chooseWritingPlaces(places: setup.places))
        }
        withAnimation(reduceMotion ? nil : .smooth) { setup.step = step }
    }

    // MARK: Parts

    /// The three parts by name, each over one dot per page: the current page's
    /// dot is a short bar, pages done are filled.
    private var parts: some View {
        HStack(spacing: DesignTokens.gapPage) {
            ForEach(declaration.parts, id: \.self) { part in
                let pages = declaration.steps.indices.filter { declaration.steps[$0].part == part.id }
                VStack(spacing: DesignTokens.gapTight) {
                    Text(text(part.title))
                        .macTextStyle(.subheadline)
                        .fontWeight(current?.part == part.id ? .semibold : .regular)
                        .foregroundStyle(current?.part == part.id ? AnyShapeStyle(.primary) : AnyShapeStyle(supportingInk))
                    HStack(spacing: DesignTokens.gapTight) {
                        ForEach(pages, id: \.self) { page in
                            Capsule()
                                .fill(page <= index ? AnyShapeStyle(MacLayout.welcomeInk) : AnyShapeStyle(.quaternary))
                                .frame(width: page == index ? 16 : 6, height: 6)
                        }
                    }
                }
            }
        }
        .animation(reduceMotion ? nil : .smooth, value: index)
        .padding(.top, DesignTokens.gapRelated)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(SettingsDeclaration.text("onboarding-progress", "\(index + 1)")
            .replacingOccurrences(of: "{IBIS_COUNT}", with: "\(steps.count)"))
    }

    // MARK: Pages

    @ViewBuilder private var page: some View {
        let title = current.map { text($0.title) } ?? ""
        let line = current.map { text($0.line) } ?? ""
        switch setup.step {
        case .hello:
            WelcomePage(title: title, line: line) {
                MacBrandMark(size: MacLayout.welcomeMark)
            } teach: {
                EmptyView()
            } content: {
                hello
            }
        case .library:
            WelcomePage(title: title, line: line) {
                symbol("books.vertical.fill")
            } teach: {
                note(text(declaration.helloNote))
            } content: {
                WelcomeForm { librarySetup }
            }
        case .practice:
            WelcomePage(title: title, line: line) {
                symbol("text.cursor")
            } teach: {
                trySteps
            } content: {
                practiceSetup
            }
        case .moves:
            WelcomePage(title: title, line: line) {
                symbol("keyboard")
            } teach: {
                EmptyView()
            } content: {
                VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
                    WelcomeForm { Section { ForEach(declaration.moves, id: \.self) { tipRow($0) } } }
                    Button(text(declaration.tryOpen), action: practice)
                        .buttonStyle(.glass)
                        .disabled(model.busy)
                        .padding(.horizontal, DesignTokens.gapPage)
                }
            }
        case .writing:
            WelcomePage(title: title, line: line) {
                symbol("square.and.pencil")
            } teach: {
                note(text(declaration.writingFooter))
            } content: {
                WelcomeForm {
                    writing
                    if showsOffice { office }
                    if obsidian.shows { obsidianSetup }
                }
                .onAppear { obsidian.refresh() }
            }
        case .settings:
            WelcomePage(title: title, line: line) {
                symbol("gearshape")
            } teach: {
                EmptyView()
            } content: {
                WelcomeForm { recommendedSettings }
            }
        case .ready:
            WelcomePage(title: title, line: line) {
                MacBrandMark(size: MacLayout.welcomeMark)
            } teach: {
                note(text(declaration.readyHelp))
            } content: {
                WelcomeForm { ready }
            }
        }
    }

    private func symbol(_ name: String) -> some View {
        Image(systemName: name).resizable().scaledToFit().foregroundStyle(MacLayout.welcomeInk)
            .frame(height: MacLayout.appIconWidth)
    }

    private func note(_ words: String) -> some View {
        Text(words).macTextStyle(.subheadline).foregroundStyle(supportingInk)
            .fixedSize(horizontal: false, vertical: true)
    }

    // MARK: Hello

    /// What Ibis found, as a quiet glass line, then its three facts.
    private var hello: some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
            if savedZotero || model.zoteroPresence.map({ $0 != .absent }) == true {
                Label {
                    Text(text(declaration.helloFound))
                } icon: {
                    Image(systemName: "checkmark.circle.fill").foregroundStyle(.green)
                }
                .padding(.vertical, DesignTokens.gapRelated)
                .padding(.horizontal, DesignTokens.gapSection)
                .glassEffect(.regular, in: Capsule())
                .padding(.horizontal, DesignTokens.gapPage)
                .transition(.opacity)
            }
            WelcomeForm {
                Section {
                    ForEach(declaration.facts, id: \.self) { fact in
                        Label {
                            Text(text(fact.title))
                            Text(text(fact.line)).foregroundStyle(supportingInk)
                        } icon: {
                            Image(systemName: Self.factSymbol(fact.id))
                                .foregroundStyle(MacLayout.welcomeInk)
                                .frame(width: MacLayout.iconWidth)
                        }
                        .accessibilityElement(children: .combine)
                    }
                }
            }
        }
        .macTextStyle(.body)
        .animation(reduceMotion ? nil : .smooth, value: model.zoteroPresence)
    }

    private static func factSymbol(_ id: OnboardingFactId) -> String {
        switch id {
        case .library: "books.vertical"
        case .anywhere: "keyboard"
        case .local: "lock.laptopcomputer"
        }
    }

    // MARK: First citation

    /// The numbered steps: each number turns into a tick, with a bounce, as it happens.
    private var trySteps: some View {
        let done = [setup.opened || setup.landed != nil, setup.landed != nil, setup.landed != nil]
        return VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
            ForEach(Array(declaration.trySteps.enumerated()), id: \.offset) { number, id in
                let ticked = done.indices.contains(number) && done[number]
                Label {
                    Text(number == 0 ? firstStep : text(id))
                } icon: {
                    Image(systemName: ticked ? "checkmark.circle.fill" : "\(number + 1).circle")
                        .foregroundStyle(ticked ? AnyShapeStyle(.green) : AnyShapeStyle(supportingInk))
                        .contentTransition(reduceMotion ? .identity : .symbolEffect(.replace))
                        .symbolEffect(.bounce, options: .nonRepeating, value: ticked)
                }
                .accessibilityAddTraits(ticked ? .isSelected : [])
            }
        }
        .macTextStyle(.body)
        .animation(reduceMotion ? nil : .smooth, value: setup.landed)
    }

    private var firstStep: String {
        if let keys = shortcuts.active?.label { return SettingsDeclaration.text(declaration.trySteps[0], keys) }
        return text(declaration.tryStepButton)
    }

    /// A sentence in a glass field, as a document shows it; the practice
    /// citation lands at the caret.
    private var practiceBox: some View {
        let scale = PickerScale(.larger)
        return HStack(spacing: scale.tightSpacing) {
            Text(text(declaration.trySentence)).foregroundStyle(supportingInk)
            if let landed = setup.landed {
                Text(landed)
                    .foregroundStyle(.primary)
                    .padding(.horizontal, scale.tightSpacing)
                    .background(MacLayout.welcomeInk.opacity(0.12), in: RoundedRectangle(cornerRadius: DesignTokens.radiusSmall))
                    .transition(reduceMotion ? .opacity : .scale(scale: 0.8).combined(with: .opacity))
            }
            WelcomeCaret(height: scale.iconWidth, still: reduceMotion)
        }
        .font(scale.font(.title3))
        .environment(\.pickerScale, scale)
        .padding(.vertical, scale.spacing)
        .padding(.horizontal, scale.inset)
        .frame(maxWidth: .infinity, alignment: .leading)
        .glassEffect(.regular, in: RoundedRectangle(cornerRadius: DesignTokens.radiusCard))
        .animation(reduceMotion ? nil : .bouncy, value: setup.landed)
        .accessibilityElement(children: .combine)
    }

    /// The practice page, then the shortcut (changeable in place) and a button for those who would rather click.
    private var practiceSetup: some View {
        let keys = shortcuts.active?.label
        return VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
            practiceBox
                .padding(.horizontal, DesignTokens.gapPage)
            WelcomeForm {
                Section {
                    LabeledContent {
                        if shortcuts.recording {
                            Text(PickerWords.text(.recordShortcut)).foregroundStyle(supportingInk)
                        } else if let keys {
                            PickerKeycap(glyph: keys)
                        }
                        // The recorder Settings uses: Change…, then type the new shortcut; Esc cancels.
                        Button(text(declaration.change), action: shortcuts.beginRecording)
                            .disabled(shortcuts.recording)
                            .accessibilityLabel(PickerWords.text(.shortcutCardChange))
                    } label: {
                        Text(PickerWords.text(.shortcut))
                        if let issue = shortcuts.issue { Text(PickerWords.text(issue)).foregroundStyle(supportingInk) }
                    }
                    LabeledContent {
                        Button(text(setup.landed == nil ? declaration.tryOpen : declaration.tryDoneButton), action: practice)
                            .disabled(model.busy)
                    } label: {
                        Text(text(declaration.sample))
                        Text(text("settings-welcome-sample-line")).foregroundStyle(supportingInk)
                    }
                }
            }
        }
    }

    /// One key: what it does, then its keycap.
    private func tipRow(_ tip: OnboardingTip) -> some View {
        LabeledContent {
            if let keys = tip.keys { PickerKeycap(glyph: keys) }
        } label: {
            Text(text(tip.title))
            Text(text(tip.line)).foregroundStyle(supportingInk)
        }
        .accessibilityElement(children: .combine)
    }

    // MARK: Library

    /// Every step's rows are one kind: a label with one trailing mark or
    /// value, so they share one height and baseline.
    @ViewBuilder private var librarySetup: some View {
        Section {
            if savedZotero || model.zoteroPresence.map({ $0 != .absent }) == true {
                choice(declaration.zotero, icon: Self.zoteroIcon.map { AnyView(Image(nsImage: $0).resizable().scaledToFit()) }
                           ?? AnyView(Image(systemName: "books.vertical").imageScale(.large)),
                       appIcon: Self.zoteroIcon != nil, selected: savedZotero && !setup.sample,
                       subtitle: text(openingZotero ? declaration.zoteroOpening : declaration.zoteroFound),
                       detail: savedZotero || openingZotero ? nil : text("settings-welcome-recommended"),
                       busy: openingZotero) {
                    if savedZotero { setup.sample = false }
                    else {
                        setup.openingZotero = true
                        model.apply(.chooseZotero) { setup.sample = false }
                    }
                }
            }
            let file = !setup.sample && libraries.saved?.file != nil ? libraries.saved : nil
            choice(declaration.file, icon: Image(systemName: "doc.text").imageScale(.large), selected: file != nil,
                   subtitle: file?.name ?? text("settings-welcome-file-line"), action: choose)
            let online = !setup.sample && !(model.saved?.zoteroWeb ?? []).isEmpty
            choice(declaration.zoteroWeb, icon: Image(systemName: "globe").imageScale(.large), selected: online,
                   subtitle: text(declaration.zoteroWebLine), action: zoteroWeb)
            choice(declaration.create, icon: Image(systemName: "doc.badge.plus").imageScale(.large),
                   subtitle: text("settings-welcome-create-line"), action: create)
            choice(declaration.sample, icon: Image(systemName: "sparkles").imageScale(.large),
                   selected: setup.sample || (model.saved?.sampleSelected ?? (libraries.saved == nil)),
                   subtitle: text("settings-welcome-sample-line"), action: chooseSample)
            if model.previousNightlyZotero == .available, libraries.saved == nil {
                choice(PickerWords.text(.usePreviousZotero), icon: Image(systemName: "clock.arrow.circlepath").imageScale(.large)) {
                    model.apply(.restoreNightly) { setup.sample = false }
                }
            }
        } footer: {
            Text(model.problem ?? libraries.replacementMessage ?? text("settings-welcome-library-footer"))
                .foregroundStyle(supportingInk)
        }
        .disabled(model.busy || libraries.isReplacing)
        // The page never scrolls: other libraries found wait in Settings when the page is full.
        if model.foundLibraries.contains(where: { $0.file != libraries.saved?.file }),
           model.previousNightlyZotero != .available {
            Section(text("settings-found-title")) {
                FoundLibraryRows(model: model, libraries: libraries) { setup.sample = false }
            }
        }
    }

    /// The places to write, any number of them; the order chosen is kept.
    private var writing: some View {
        Section {
            ForEach(declaration.writing, id: \.self) { place in
                let chosen = setup.places.contains(place.id)
                choice(place.title, icon: WritingPlaceMark(place: place.id),
                       appIcon: WritingPlaceMark.isAppIcon(place.id), selected: chosen,
                       value: place.example ?? place.line.map(text), mark: false) {
                    if chosen { setup.places.removeAll { $0 == place.id } } else { setup.places.append(place.id) }
                }
            }
        }
    }

    /// Word, PowerPoint or Excel is installed: offer the add-in, which needs Ibis running.
    private var office: some View {
        Section {
            Button(action: word.setUp) {
                LabeledContent {
                    if word.state == "ready" {
                        Image(systemName: "checkmark")
                            .foregroundStyle(Color.accentColor)
                            .accessibilityLabel(text(declaration.done))
                    } else if word.state == "working" {
                        ProgressView().controlSize(.small)
                    } else {
                        Image(systemName: "chevron.forward").foregroundStyle(.secondary).accessibilityHidden(true)
                    }
                } label: {
                    Text(text(declaration.officeButton))
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(word.state == "ready" || word.state == "working")
            .onAppear { word.refresh() }
        }
    }

    /// Obsidian lists vaults: offer the plugin in each, the switches Settings shows.
    /// The page never resizes, so only the newest fit: one beside Office, two alone;
    /// the footer then says the others are in Settings.
    private var obsidianSetup: some View {
        let limit = showsOffice ? 1 : 2
        return Section {
            ObsidianVaultRows(pane: obsidian, limit: limit)
        } header: {
            // Beside Office, the vaults need their app's name; alone, the title says it.
            if showsOffice { Text(PickerWords.text(.settingsObsidian)) }
        } footer: {
            if obsidian.vaults.count > limit {
                Text(PickerWords.text(.settingsWelcomeObsidianMore)).foregroundStyle(supportingInk)
            }
        }
    }

    // MARK: Ready

    /// Where Ibis waits and the opening shortcut, then the engine's keys to keep.
    /// The recommended settings as one switch, then each of its settings with why it
    /// helps, then what most people never need, named and left off.
    @ViewBuilder private var recommendedSettings: some View {
        let bundle = declaration.recommended
        let outcomes = model.saved?.recommended
        let state = loginItem.recommendedState(outcomes)
        Section {
            Toggle(isOn: Binding(get: { state != .off },
                                 set: { on in
                                     model.apply(.useRecommended(on: on))
                                     // Open at Login is the system's, so the app flips it with the rest.
                                     if loginItem.status.canToggle { loginItem.setEnabled(on) }
                                 })) {
                Text(text(bundle.title))
                Text(state == .customised ? outcomes?.customisedText ?? "" : text(bundle.line))
            }
            .toggleStyle(.switch)
        }
        Section {
            ForEach(bundle.rows, id: \.id) { row in
                SettingsRowView(row: row, model: model, shortcuts: shortcuts, loginItem: loginItem,
                                libraries: libraries, fixLibrary: { _ in }, focus: $focusedRow)
            }
        }
        Section {
            LabeledContent {
                EmptyView()
            } label: {
                Text(text(bundle.extrasTitle))
                Text(bundle.extras.map { text($0.label) }.joined(separator: ", "))
            }
            .foregroundStyle(supportingInk)
        }
    }

    @ViewBuilder private var ready: some View {
        Section {
            LabeledContent {
                if let keys = shortcuts.active?.label { PickerKeycap(glyph: keys) }
            } label: {
                Text(text(declaration.open))
                Text(text(declaration.home)).foregroundStyle(supportingInk)
            }
            .accessibilityElement(children: .combine)
            ForEach(declaration.keep, id: \.self) { tipRow($0) }
        }
    }

    /// The installed Office apps, in their usual order.
    private static let officeApps = ["com.microsoft.Word", "com.microsoft.Powerpoint", "com.microsoft.Excel"]
        .compactMap { NSWorkspace.shared.urlForApplication(withBundleIdentifier: $0) }
    private static let zoteroIcon = NSWorkspace.shared.urlForApplication(withBundleIdentifier: "org.zotero.zotero")
        .map { NSWorkspace.shared.icon(forFile: $0.path) }

    private var savedZotero: Bool { model.saved?.zoteroSelection != nil }

    /// A library choice: its icon, title and one line saying what it is,
    /// then an optional trailing note and its check or chevron.
    /// A chevron says a choice opens something; a multiple choice shows only its check.
    private func choice(_ title: String, icon: some View, appIcon: Bool = false, selected: Bool = false,
                        subtitle: String? = nil, detail: String? = nil, value: String? = nil, mark: Bool = true,
                        busy: Bool = false, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            LabeledContent {
                if let detail { Pill(text: detail, tint: MacLayout.welcomeInk) }
                if let value { Text(value).foregroundStyle(supportingInk).lineLimit(1) }
                // Both marks reserve the column, so every row's value ends at one edge.
                ZStack {
                    Image(systemName: "checkmark").hidden()
                    Image(systemName: "chevron.forward").hidden()
                    if busy { ProgressView().controlSize(.small) }
                    Image(systemName: selected ? "checkmark" : "chevron.forward")
                        .opacity(!busy && (selected || mark) ? 1 : 0)
                        .foregroundStyle(selected ? Color.accentColor : .secondary)
                        .contentTransition(reduceMotion ? .identity : .symbolEffect(.replace))
                        .animation(reduceMotion ? nil : .default, value: selected)
                        .background(GeometryReader { geometry in
                            Color.clear.preference(key: WelcomeChecks.self,
                                                   value: selected && ReviewState.requested != nil
                                                       ? geometry.frame(in: .global) : nil)
                        })
                }
                .accessibilityHidden(true)
            } label: {
                // One icon column, so titles line up whatever the icon.
                Label {
                    Text(text(title))
                    if let subtitle { Text(subtitle).foregroundStyle(supportingInk) }
                } icon: {
                    icon
                        .frame(width: MacLayout.iconWidth, height: MacLayout.iconWidth)
                        .foregroundStyle(supportingInk)
                        .anchor(.welcomeAppIcon, if: appIcon && ReviewState.requested != nil)
                }
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }

    // MARK: Navigation

    /// Back and Continue in the standard place; practice pages add Skip
    /// Practice, which goes on to Where you write, until the citation lands.
    private var navigation: some View {
        HStack {
            if index > 0 {
                Button(text("onboarding-back")) { go(to: steps[index - 1]) }
                    .buttonStyle(.glass)
            }
            Spacer()
            if current?.skippable == true, setup.landed == nil,
               let after = steps.indices.last(where: { declaration.steps[$0].part == .practice }).map({ $0 + 1 }),
               after < steps.count {
                Button(text(declaration.skipPractice)) { go(to: steps[after]) }
                    .buttonStyle(.plain)
                    .foregroundStyle(supportingInk)
            }
            Button(continueTitle) {
                if isLast { finish() } else { go(to: steps[index + 1]) }
            }
            .buttonStyle(.glassProminent)
            .keyboardShortcut(.defaultAction)
            .disabled(setup.step == .library ? !mayContinue : model.busy)
            .anchor(.systemButton, if: ReviewState.requested != nil)
        }
        .macTextStyle(.body)
        .padding([.horizontal, .bottom], DesignTokens.gapPage)
    }

    private var continueTitle: String {
        switch setup.step {
        case _ where isLast: text(declaration.finish)
        case .hello: text("settings-welcome-get-started")
        default: text("onboarding-next")
        }
    }

    private func chooseSample() {
        setup.sample = true
    }
}

/// One Welcome page in two equal columns, centred together above the
/// navigation: the illustration, title, line and what to know on the left;
/// the page's own rows on the right.
private struct WelcomePage<Illustration: View, Teach: View, Content: View>: View {
    let title: String
    let line: String
    @ViewBuilder let illustration: Illustration
    @ViewBuilder let teach: Teach
    @ViewBuilder let content: Content

    var body: some View {
        HStack(alignment: .center, spacing: DesignTokens.gapPage) {
            VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
                illustration
                    .padding(.bottom, DesignTokens.gapRelated)
                    .accessibilityHidden(true)
                Text(title).macTextStyle(.largeTitle)
                    .accessibilityAddTraits(.isHeader)
                    .fixedSize(horizontal: false, vertical: true)
                Text(line).macTextStyle(.body)
                    .foregroundStyle(supportingInk)
                    .fixedSize(horizontal: false, vertical: true)
                teach
                    .padding(.top, DesignTokens.gapRelated)
            }
            .frame(width: CGFloat(LayoutTokens.welcomeColumn), alignment: .leading)
            content
                .frame(maxWidth: .infinity)
        }
        .multilineTextAlignment(.leading)
        .padding(.horizontal, DesignTokens.gapPage)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

/// A step's grouped rows at their own height, so the page block centres
/// instead of the form filling the window.
private struct WelcomeForm<Rows: View>: View {
    @ViewBuilder let rows: Rows
    @State private var height: CGFloat = 0

    var body: some View {
        Form { rows }
            .formStyle(.grouped)
            .scrollContentBackground(.hidden)
            .scrollBounceBehavior(.basedOnSize)
            .multilineTextAlignment(.leading)
            .onScrollGeometryChange(for: CGFloat.self) { $0.contentSize.height } action: { _, measured in
                height = measured
            }
            .frame(maxHeight: height)
    }
}

/// A text caret that blinks as a document's does; still when motion is reduced.
private struct WelcomeCaret: View {
    let height: CGFloat
    let still: Bool

    var body: some View {
        if still {
            caret(visible: true)
        } else {
            TimelineView(.periodic(from: .now, by: 0.53)) { context in
                caret(visible: Int(context.date.timeIntervalSinceReferenceDate / 0.53).isMultiple(of: 2))
            }
        }
    }

    private func caret(visible: Bool) -> some View {
        Capsule().fill(Color.accentColor).frame(width: 2, height: height).opacity(visible ? 1 : 0)
            .accessibilityHidden(true)
    }
}
