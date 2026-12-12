import AppKit
import CIbisNative
import SwiftUI
import UniformTypeIdentifiers

/// Welcome: five pages, the same on every system. Hello, choose a library,
/// try one citation in the real picker over sample papers, say where you
/// write, then the keys worth knowing. Closing at any page leaves a working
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
            window?.center()
        }
        super.showWindow(sender)
        window?.makeKeyAndOrderFront(sender)
        refreshFacts()
        model.discoverLibrary()
    }

    /// On the Try it page the opening shortcut opens the practice picker, so
    /// the first press of the real key ends in Welcome, not in another app.
    var answersShortcut: Bool {
        window?.isVisible == true && setup.step == .practice && !shortcuts.recording
    }

    /// The practice citation lands in the Try it page's sentence. False when
    /// Welcome isn't on that page, so a practice from elsewhere stays in the picker.
    func practiceLanded(_ citation: String) -> Bool {
        guard window?.isVisible == true, setup.step == .practice else { return false }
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
    @Published var step = OnboardingStepId.hello
    /// Where the person writes, in the order chosen.
    @Published var places: [WritingPlace] = []
    /// The practice citation, once it has landed on the Try it page.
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

    private var declaration: Onboarding { SettingsDeclaration.onboarding }
    private var text: (String) -> String { SettingsDeclaration.text }
    private var mayContinue: Bool { (setup.sample || libraries.saved != nil) && !model.busy && !libraries.isReplacing }

    /// The engine's pages, in its order.
    private var steps: [OnboardingStepId] { declaration.steps.map(\.id) }
    private var index: Int { steps.firstIndex(of: setup.step) ?? 0 }
    private var isLast: Bool { index == steps.count - 1 }
    private func words(_ step: OnboardingStepId) -> OnboardingStep? { declaration.steps.first { $0.id == step } }

    /// The Office row shows when a chosen place brings it and an Office app is installed.
    private var showsOffice: Bool {
        setup.reviewOffice
            || (!Self.officeApps.isEmpty && declaration.writing.contains { $0.office && setup.places.contains($0.id) })
    }

    /// Every page is a hero (illustration, title, one line) over the page's
    /// content, centred in a fixed 3:2 window over a soft wash of the bird's
    /// colour, then the page dots with Back and Continue. Pages trade places
    /// with a short blur; the window never resizes.
    var body: some View {
        VStack(spacing: 0) {
            page
                .id(setup.step)
                .transition(reduceMotion ? AnyTransition.opacity : AnyTransition(BlurReplaceTransition(configuration: .downUp)))
            navigation
        }
        .frame(width: MacLayout.welcomeSize.width, height: MacLayout.welcomeSize.height)
        .background(alignment: .top) {
            LinearGradient(colors: [MacLayout.welcomeWash, .clear], startPoint: .top, endPoint: .center)
                .ignoresSafeArea()
        }
        .dynamicTypeSize((model.saved?.preferences.textSize ?? .default).dynamicTypeSize)
        .onPreferenceChange(AnchorFrames.self) { setup.reviewAnchors = $0 }
        .onPreferenceChange(WelcomeChecks.self) { setup.checks = $0 }
    }

    private func go(to step: OnboardingStepId) {
        // Leaving the places page forward saves what they set; review captures save nothing.
        let forward = (steps.firstIndex(of: step) ?? 0) > index
        if setup.step == .writing, forward, ReviewState.requested == nil {
            model.apply(.chooseWritingPlaces(places: setup.places))
        }
        withAnimation(reduceMotion ? nil : .smooth) { setup.step = step }
    }

    @ViewBuilder private var page: some View {
        let title = words(setup.step).map { text($0.title) } ?? ""
        let line = words(setup.step).map { text($0.line) } ?? ""
        switch setup.step {
        case .hello:
            WelcomePage(title: title, line: line, hero: MacLayout.welcomeHero) {
                MacBrandMark(size: MacLayout.welcomeHero)
            } content: {
                hello
            }
        case .library:
            WelcomePage(title: title, line: line, hero: MacLayout.appIconWidth) {
                Image(systemName: "books.vertical.fill").resizable().scaledToFit()
                    .foregroundStyle(MacLayout.welcomeInk)
            } content: {
                WelcomeForm { librarySetup }
            }
        case .practice:
            WelcomePage(title: title, line: line, hero: MacLayout.welcomeMark) {
                practiceBox
            } content: {
                practiceSetup
            }
        case .writing:
            WelcomePage(title: title, line: line, hero: MacLayout.appIconWidth) {
                Image(systemName: "square.and.pencil").resizable().scaledToFit()
                    .foregroundStyle(MacLayout.welcomeInk)
            } content: {
                WelcomeForm {
                    writing
                    if showsOffice { office }
                    if obsidian.shows { obsidianSetup }
                }
                .onAppear { obsidian.refresh() }
            }
        case .tour:
            WelcomePage(title: title, line: line, hero: MacLayout.appIconWidth) {
                Image(systemName: "keyboard").resizable().scaledToFit()
                    .foregroundStyle(MacLayout.welcomeInk)
            } content: {
                tour
                WelcomeForm { home }
            }
        }
    }

    // MARK: Hello

    /// What Ibis found, as a quiet glass line, then what Ibis is not.
    private var hello: some View {
        VStack(spacing: MacLayout.windowInset) {
            if savedZotero || model.zoteroPresence.map({ $0 != .absent }) == true {
                Label {
                    Text(text(declaration.helloFound))
                } icon: {
                    Image(systemName: "checkmark.circle.fill").foregroundStyle(.green)
                }
                .padding(.vertical, MacLayout.spacing)
                .padding(.horizontal, MacLayout.inset)
                .glassEffect(.regular, in: Capsule())
                .transition(.opacity)
            }
            Text(text(declaration.helloNote)).macTextStyle(.subheadline).foregroundStyle(supportingInk)
                .fixedSize(horizontal: false, vertical: true)
        }
        .macTextStyle(.body)
        .padding(.top, MacLayout.formInset)
        .animation(reduceMotion ? nil : .smooth, value: model.zoteroPresence)
    }

    // MARK: Try it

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
                    .background(MacLayout.welcomeInk.opacity(0.12), in: RoundedRectangle(cornerRadius: scale.tightSpacing))
                    .transition(reduceMotion ? .opacity : .scale(scale: 0.8).combined(with: .opacity))
            }
            WelcomeCaret(height: scale.iconWidth, still: reduceMotion)
        }
        .font(scale.font(.title2))
        .environment(\.pickerScale, scale)
        .padding(.vertical, scale.spacing)
        .padding(.horizontal, scale.inset)
        .fixedSize()
        .glassEffect(.regular, in: Capsule())
        .animation(reduceMotion ? nil : .bouncy, value: setup.landed)
        .accessibilityElement(children: .combine)
    }

    /// What to do, then the shortcut (changeable in place) and a button for
    /// those who would rather click. Once the citation lands, the line says so.
    private var practiceSetup: some View {
        let keys = shortcuts.active?.label
        return VStack(spacing: MacLayout.spacing) {
            Group {
                if setup.landed != nil {
                    Label {
                        Text(keys.map { SettingsDeclaration.text(declaration.tryDone, $0) } ?? text(declaration.tryDoneOpen))
                    } icon: {
                        Image(systemName: "checkmark.circle.fill").foregroundStyle(.green)
                            .symbolEffect(.bounce, options: .nonRepeating, isActive: !reduceMotion)
                    }
                } else if let keys {
                    Text(SettingsDeclaration.text(declaration.tryPrompt, keys))
                } else {
                    Text(text(declaration.tryPromptButton))
                }
            }
            .macTextStyle(.title3)
            .fixedSize(horizontal: false, vertical: true)
            .accessibilityAddTraits(.updatesFrequently)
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
                } footer: {
                    Text(text("settings-welcome-shortcut-change")).foregroundStyle(supportingInk)
                }
            }
        }
        .animation(reduceMotion ? nil : .smooth, value: setup.landed)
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
                       subtitle: text("settings-welcome-zotero-found"),
                       detail: savedZotero ? nil : text("settings-welcome-recommended")) {
                    if savedZotero { setup.sample = false }
                    else { model.apply(.chooseZotero) { setup.sample = false } }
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
            choice(declaration.sample, icon: Image(systemName: "sparkles").imageScale(.large), selected: setup.sample,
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
        if model.foundLibraries.contains(where: { $0.file != libraries.saved?.file }) {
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
        } footer: {
            Text(text(declaration.writingFooter)).foregroundStyle(supportingInk)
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
        } footer: {
            Text(text("settings-welcome-office-footer")).foregroundStyle(supportingInk)
        }
    }

    /// Obsidian lists vaults: offer the plugin in each, the switches Settings shows.
    /// The page never resizes, so only the newest fit: two beside Office, three alone;
    /// the footer then says the others are in Settings.
    private var obsidianSetup: some View {
        let limit = showsOffice ? 2 : 3
        return Section {
            ObsidianVaultRows(pane: obsidian, limit: limit)
        } header: {
            // Beside Office, the vaults need their app's name; alone, the title says it.
            if showsOffice { Text(PickerWords.text(.settingsObsidian)) }
        } footer: {
            // When some vaults wait in Settings, that line takes the footer's place, so it fits.
            Text(PickerWords.text(obsidian.vaults.count > limit ? .settingsWelcomeObsidianMore : .settingsObsidianFooter))
                .foregroundStyle(supportingInk)
        }
    }

    /// The installed Office apps, in their usual order.
    private static let officeApps = ["com.microsoft.Word", "com.microsoft.Powerpoint", "com.microsoft.Excel"]
        .compactMap { NSWorkspace.shared.urlForApplication(withBundleIdentifier: $0) }
    private static let obsidianApp = ["md.obsidian"]
        .compactMap { NSWorkspace.shared.urlForApplication(withBundleIdentifier: $0) }
    private static let zoteroIcon = NSWorkspace.shared.urlForApplication(withBundleIdentifier: "org.zotero.zotero")
        .map { NSWorkspace.shared.icon(forFile: $0.path) }

    private var savedZotero: Bool { libraries.saved != nil && libraries.saved?.file == nil }

    /// A library choice: its icon, title and one line saying what it is,
    /// then an optional trailing note and its check or chevron.
    /// A chevron says a choice opens something; a multiple choice shows only its check.
    private func choice(_ title: String, icon: some View, appIcon: Bool = false, selected: Bool = false,
                        subtitle: String? = nil, detail: String? = nil, value: String? = nil, mark: Bool = true,
                        action: @escaping () -> Void) -> some View {
        Button(action: action) {
            LabeledContent {
                if let detail { Pill(text: detail, tint: MacLayout.welcomeInk) }
                if let value { Text(value).foregroundStyle(supportingInk).lineLimit(1) }
                // Both marks reserve the column, so every row's value ends at one edge.
                ZStack {
                    Image(systemName: "checkmark").hidden()
                    Image(systemName: "chevron.forward").hidden()
                    Image(systemName: selected ? "checkmark" : "chevron.forward")
                        .opacity(selected || mark ? 1 : 0)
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

    // MARK: Tour

    /// The keys a newcomer reaches for first: the key, then what it does,
    /// one row each, keys right-aligned in their own column.
    private var tour: some View {
        Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: MacLayout.columnGap,
             verticalSpacing: MacLayout.spacing) {
            ForEach(declaration.tour, id: \.self) { tip in
                GridRow {
                    Group {
                        if let keys = tip.keys { PickerKeycap(glyph: keys) } else { Color.clear.frame(width: 0, height: 0) }
                    }
                    .gridColumnAlignment(.trailing)
                    VStack(alignment: .leading, spacing: 0) {
                        Text(text(tip.title)).fontWeight(.semibold)
                        Text(text(tip.line)).macTextStyle(.subheadline).foregroundStyle(supportingInk)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
                .accessibilityElement(children: .combine)
            }
        }
        .macTextStyle(.body)
        .multilineTextAlignment(.leading)
        .padding(.top, MacLayout.spacing)
        .padding(.horizontal, MacLayout.formInset)
    }

    /// Open at Login, on, so Ibis is there when the shortcut is pressed, and online
    /// lookups; the footer says where Ibis waits.
    private var home: some View {
        Section {
            if loginItem.status != .unavailable {
                LabeledContent {
                    // macOS holds the answer: a fresh install registered before Welcome showed.
                    Toggle(isOn: Binding(get: { loginItem.status.isOn }, set: loginItem.setEnabled)) {
                        Text(text(declaration.login))
                    }
                    .labelsHidden()
                    .toggleStyle(.switch)
                    .disabled(loginItem.status == .needsApproval)
                } label: {
                    Text(text(declaration.login))
                }
                // When macOS refuses or waits for approval, say so, as Settings does.
                LoginItemNotice(item: loginItem)
            }
            // Basic lookups are on from the first run; the line says what they send.
            if case let .preference(key) = declaration.online.binding {
                LabeledContent {
                    Toggle(isOn: Binding(get: { model.preference(key)?.isOn ?? false },
                                         set: { model.change(key, .boolean($0)) })) {
                        Text(text(declaration.online.label))
                    }
                    .labelsHidden()
                    .toggleStyle(.switch)
                } label: {
                    Text(text(declaration.online.label))
                    Text(text(declaration.online.helpLine))
                }
            }
        } footer: {
            Text(text(declaration.home)).foregroundStyle(supportingInk)
        }
    }

    // MARK: Navigation

    /// The page dots, then Back and Continue in the standard place. Try it
    /// can be skipped: its Continue reads Skip until the citation lands.
    private var navigation: some View {
        HStack {
            HStack(spacing: MacLayout.spacing) {
                ForEach(steps.indices, id: \.self) { step in
                    Image(systemName: "circle.fill")
                        .imageScale(.small)
                        .font(.caption2)
                        .foregroundStyle(step == index ? AnyShapeStyle(.primary) : AnyShapeStyle(.tertiary))
                }
            }
            .animation(reduceMotion ? nil : .smooth, value: index)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(SettingsDeclaration.text("onboarding-progress", "\(index + 1)")
                .replacingOccurrences(of: "{IBIS_COUNT}", with: "\(steps.count)"))
            Spacer()
            if index > 0 {
                Button(text("onboarding-back")) { go(to: steps[index - 1]) }
                    .buttonStyle(.glass)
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
        .padding([.horizontal, .bottom], MacLayout.formInset)
    }

    private var continueTitle: String {
        switch setup.step {
        case _ where isLast: text(declaration.finish)
        case .hello: text("settings-welcome-get-started")
        case .practice where setup.landed == nil: text(declaration.skip)
        default: text("onboarding-next")
        }
    }

    private func chooseSample() {
        setup.sample = true
    }
}

/// One Welcome step: the hero over the step's content, the two centred
/// together in a column above the navigation, with equal space above and below.
private struct WelcomePage<Illustration: View, Content: View>: View {
    let title: String
    let line: String
    /// The illustration's height: larger on light steps, smaller on dense ones.
    let hero: CGFloat
    @ViewBuilder let illustration: Illustration
    @ViewBuilder let content: Content

    /// A page taller than the window, at a large text size, scrolls rather than clipping.
    var body: some View {
        ViewThatFits(in: .vertical) {
            page
            ScrollView { page.padding(.vertical, MacLayout.spacing) }
                .scrollBounceBehavior(.basedOnSize)
        }
    }

    private var page: some View {
        VStack(spacing: MacLayout.spacing) {
            Spacer(minLength: 0)
            illustration
                .frame(height: hero)
                .padding(.bottom, MacLayout.spacing)
                .accessibilityHidden(true)
            Text(title).macTextStyle(.largeTitle)
                .accessibilityAddTraits(.isHeader)
            Text(line).macTextStyle(.body)
                .foregroundStyle(supportingInk)
                .fixedSize(horizontal: false, vertical: true)
            content
            Spacer(minLength: 0)
        }
        .multilineTextAlignment(.center)
        .frame(width: CGFloat(LayoutTokens.welcomeWidth))
        .frame(maxWidth: .infinity)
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
