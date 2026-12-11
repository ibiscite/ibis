import AppKit
import CIbisNative
import SwiftUI
import UniformTypeIdentifiers

@MainActor
final class WelcomeWindow: NSWindowController, NSWindowDelegate {
    private let model: SettingsModel
    private let shortcuts: OpeningShortcuts
    private let loginItem: LoginItem
    private let setup: WelcomeSetup

    init(engine: EngineClient, shortcuts: OpeningShortcuts, loginItem: LoginItem, libraries: LibrarySources,
         updates: UpdateStatus?, chooseLibrary: @escaping (NSWindow, URL?) -> Void,
         openPicker: @escaping () -> Void, tryPractice: @escaping () -> Void,
         permissions: PermissionHelper = .shared, applied: @escaping (SettingsResult) -> Void) {
        let setup = WelcomeSetup(permissions: permissions)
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
            open: { [weak self, setup] in
                self?.close()
                if setup.sample { tryPractice() } else { openPicker() }
            }
        ))
    }

    required init?(coder: NSCoder) { nil }

    override func showWindow(_ sender: Any?) {
        if window?.isVisible != true { setup.step = .intro; window?.center() }
        super.showWindow(sender)
        window?.makeKeyAndOrderFront(sender)
        refreshFacts()
        model.discoverLibrary()
    }

    /// The library step with Zotero found and the sample chosen, so the review shows both rows' marks.
    func selectSampleForReview() {
        model.zoteroPresence = .available
        setup.sample = true
        showStepForReview(.library)
    }
    /// Steps after the places show the places the writing capture chose, so every
    /// capture past it counts the same dots.
    func showStepForReview(_ step: WelcomeStep) {
        if step != .intro { setup.places = Self.reviewPlaces }
        setup.step = step
    }
    /// LaTeX first, then Word: the step shows two chosen places and their order's effect.
    func chooseWritingForReview() { showStepForReview(.writing) }
    private static let reviewPlaces: [WritingPlace] = [.latex, .word]
    func recordShortcut() { shortcuts.beginRecording() }

    private func refreshFacts() {
        model.refreshPasteAccess()
        loginItem.refresh()
        model.read()
        // Obsidian's own list only: the vaults themselves are read on the Office step.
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

/// Welcome's steps, one page each; the Office step shows only where Office
/// is installed or Obsidian lists a vault.
enum WelcomeStep: CaseIterable {
    case intro, writing, library, shortcut, paste, office, features, ready
}

@MainActor
private final class WelcomeSetup: ObservableObject {
    @Published var sample = false
    @Published var step = WelcomeStep.intro {
        didSet {
            // Leaving the paste step forward answers it, allowed or not: a later
            // paste copies rather than ask macOS again on its own.
            let order = WelcomeStep.allCases
            if oldValue == .paste, (order.firstIndex(of: step) ?? 0) > (order.firstIndex(of: .paste) ?? 0),
               ReviewState.requested == nil {
                permissions.recordAsked()
            }
        }
    }
    let permissions: PermissionHelper
    /// Where the person writes, in the order chosen.
    @Published var places: [WritingPlace] = []
    var reviewAnchors: [PickerStore.Anchor: CGRect] = [:]
    var checks: CGRect?

    init(permissions: PermissionHelper) { self.permissions = permissions }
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
    let create: () -> Void
    let open: () -> Void
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private var declaration: Onboarding { SettingsDeclaration.onboarding }
    private var text: (String) -> String { SettingsDeclaration.text }
    private var mayContinue: Bool { (setup.sample || libraries.saved != nil) && !model.busy && !libraries.isReplacing }

    /// Office shows when a chosen place brings it and an Office app is installed. Places
    /// change only on their own step, so the count of dots changes there or not at all.
    private var officeChosen: Bool {
        !Self.officeApps.isEmpty && declaration.writing.contains { $0.office && setup.places.contains($0.id) }
    }
    /// A review capture of the Office step shows it on a Mac without Office too.
    private var showsOffice: Bool { officeChosen || (ReviewState.requested != nil && setup.step == .office) }
    /// Obsidian joins the step, or makes it, when its own list names a vault; the
    /// vaults themselves are read only once the step is reached.
    private var steps: [WelcomeStep] {
        WelcomeStep.allCases.filter { $0 != .office || showsOffice || obsidian.listed }
    }
    private var index: Int { steps.firstIndex(of: setup.step) ?? 0 }
    private var isLast: Bool { index == steps.count - 1 }

    /// Every step is one page: a hero (illustration, title, one line) over
    /// the step's content, centred in a fixed 3:2 window over a soft wash of
    /// the bird's colour, then the step dots with Back and Continue. Light
    /// steps get a larger hero, the library a smaller one. Pages trade places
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

    private func go(to step: WelcomeStep) {
        // Leaving the places step forward saves what they set; review captures save nothing.
        if setup.step == .writing, step != .intro, ReviewState.requested == nil {
            model.apply(.chooseWritingPlaces(places: setup.places))
        }
        withAnimation(reduceMotion ? nil : .smooth) { setup.step = step }
    }

    @ViewBuilder private var page: some View {
        switch setup.step {
        case .intro:
            WelcomePage(title: text(declaration.title), line: text(declaration.job), hero: MacLayout.welcomeHero) {
                MacBrandMark(size: MacLayout.welcomeHero)
            } content: {
                intro
            }
        case .writing:
            WelcomePage(title: text(declaration.writingTitle), line: text(declaration.writingLine),
                        hero: MacLayout.appIconWidth) {
                Image(systemName: "square.and.pencil").resizable().scaledToFit()
                    .foregroundStyle(MacLayout.welcomeInk)
            } content: {
                WelcomeForm { writing }
            }
        case .library:
            WelcomePage(title: text("settings-welcome-setup"), line: text("settings-welcome-library-line"),
                        hero: MacLayout.appIconWidth) {
                Image(systemName: "books.vertical.fill").resizable().scaledToFit()
                    .foregroundStyle(MacLayout.welcomeInk)
            } content: {
                WelcomeForm { librarySetup }
            }
        case .shortcut:
            WelcomePage(title: text("settings-welcome-shortcut-title"), line: text("settings-welcome-shortcut-line"),
                        hero: MacLayout.welcomeMark) {
                shortcutPicture
            } content: {
                WelcomeForm { startup }
            }
        case .paste:
            WelcomePage(title: text("settings-welcome-paste-title"), line: text("settings-welcome-paste-line"),
                        hero: MacLayout.welcomeMark) {
                pastePicture
            } content: {
                WelcomeForm { pasteSetup }
            }
        case .office:
            let apps = (showsOffice ? Self.officeApps : []) + (obsidian.listed ? Self.obsidianApp : [])
            // Vaults make the step dense, so its icons shrink as the library step's do.
            WelcomePage(title: appsTitle.title, line: appsTitle.line,
                        hero: obsidian.listed ? MacLayout.appIconWidth : MacLayout.welcomeHero) {
                HStack(spacing: MacLayout.columnGap) {
                    ForEach(apps, id: \.self) { app in
                        Image(nsImage: NSWorkspace.shared.icon(forFile: app.path)).resizable().scaledToFit()
                    }
                    if apps.isEmpty {
                        Image(systemName: "puzzlepiece.extension").resizable().scaledToFit()
                            .foregroundStyle(MacLayout.welcomeInk)
                    }
                }
                // Office's and Obsidian's own icons are pictures, whatever letters they draw.
                .anchor(.welcomeAppIcon, if: ReviewState.requested != nil && !apps.isEmpty)
            } content: {
                WelcomeForm {
                    if showsOffice { office }
                    if obsidian.shows { obsidianSetup }
                    // Obsidian's list names vaults Ibis can't open: say so rather than leave the page blank.
                    else if obsidian.listed { obsidianEmpty }
                }
                .onAppear { obsidian.refresh() }
            }
        case .features:
            WelcomePage(title: text(declaration.featuresTitle), line: text(declaration.featuresLine),
                        hero: MacLayout.appIconWidth) {
                Image(systemName: "square.grid.2x2").resizable().scaledToFit()
                    .foregroundStyle(MacLayout.welcomeInk)
            } content: {
                features
                if let example = setup.places.lazy
                    .compactMap({ place in declaration.writing.first { $0.id == place }?.example }).first {
                    Text(SettingsDeclaration.text(declaration.featuresExample, example))
                        .macTextStyle(.subheadline)
                        .foregroundStyle(supportingInk)
                        .padding(.top, MacLayout.windowInset)
                }
            }
        case .ready:
            let shortcut = shortcuts.active?.label
            WelcomePage(title: text("settings-welcome-ready-title"),
                        line: shortcut.map { SettingsDeclaration.text("settings-welcome-ready-line", $0) }
                            ?? text("setup-open-without-shortcut"),
                        hero: MacLayout.welcomeHero) {
                Image(systemName: "checkmark.circle.fill")
                    .resizable().scaledToFit()
                    .symbolRenderingMode(.hierarchical)
                    .foregroundStyle(.green)
                    .symbolEffect(.bounce, options: .nonRepeating, isActive: !reduceMotion)
            } content: {
                WelcomeForm { tips }
            }
        }
    }

    /// A small picker, as the shortcut opens it, with the shortcut's key cap.
    private var shortcutPicture: some View {
        let scale = PickerScale(.larger)
        return HStack(spacing: scale.columnGap) {
            MacBrandMark(size: scale.iconWidth)
            Text(text("picker-search-placeholder")).font(scale.font(.title2)).foregroundStyle(supportingInk)
            Spacer(minLength: MacLayout.welcomeMark)
            if let keys = shortcuts.active?.label {
                PickerKeycap(glyph: keys)
            } else {
                Text(PickerWords.text(.shortcutNotAssigned)).foregroundStyle(supportingInk)
            }
        }
        .environment(\.pickerScale, scale)
        .padding(.vertical, scale.spacing)
        .padding(.horizontal, scale.inset)
        .fixedSize()
        .glassEffect(.regular, in: Capsule())
    }

    /// A sentence with its citation just pasted at the cursor, beside the shortcut's picture.
    private var pastePicture: some View {
        let scale = PickerScale(.larger)
        return HStack(spacing: scale.tightSpacing) {
            Text(text("settings-welcome-paste-sentence")).foregroundStyle(supportingInk)
            Text(text("settings-welcome-paste-citation"))
                .foregroundStyle(.primary)
                .padding(.horizontal, scale.tightSpacing)
                .background(MacLayout.welcomeInk.opacity(0.12), in: RoundedRectangle(cornerRadius: scale.tightSpacing))
            WelcomeCaret(height: scale.iconWidth, still: reduceMotion)
        }
        .font(scale.font(.title2))
        .environment(\.pickerScale, scale)
        .padding(.vertical, scale.spacing)
        .padding(.horizontal, scale.inset)
        .fixedSize()
        .glassEffect(.regular, in: Capsule())
        .accessibilityElement(children: .combine)
    }

    // MARK: Rows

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

    /// The shortcut, and Open at Login (on, so Ibis is there when the shortcut is pressed).
    private var startup: some View {
        Section {
            // The recorder Settings uses: Change…, then type the new shortcut; Esc cancels.
            LabeledContent {
                // The shortcut as keys, with Change… beside it; recording asks for the new one.
                if shortcuts.recording {
                    Text(PickerWords.text(.recordShortcut)).foregroundStyle(supportingInk)
                } else if let keys = shortcuts.active?.label {
                    PickerKeycap(glyph: keys)
                }
                Button(text(declaration.change), action: shortcuts.beginRecording)
                    .disabled(shortcuts.recording)
                    .accessibilityLabel(PickerWords.text(.shortcutCardChange))
            } label: {
                Text(PickerWords.text(.shortcut))
                if let issue = shortcuts.issue { Text(PickerWords.text(issue)).foregroundStyle(supportingInk) }
            }
            if loginItem.status != .unavailable {
                LabeledContent {
                    Pill(text: text("settings-welcome-recommended"), tint: MacLayout.welcomeInk)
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
        } footer: {
            Text([text("settings-welcome-shortcut-change"),
                  loginItem.status != .unavailable ? text(declaration.loginLine) : nil].compactMap { $0 }
                .joined(separator: " "))
                .foregroundStyle(supportingInk)
        }
    }

    /// Pasting is on unless turned off here. macOS asks once for access; the row
    /// shows it as it changes, so the page answers before the person comes back.
    private var pasteSetup: some View {
        let on = model.saved?.preferences.paste ?? true
        return Section {
            LabeledContent {
                Toggle(isOn: Binding(get: { on }, set: { model.change(.paste, .boolean($0)) })) {
                    Text(text("general-paste-label"))
                }
                .labelsHidden()
                .toggleStyle(.switch)
                .disabled(model.saved == nil)
            } label: {
                Text(text("general-paste-label"))
            }
            if on {
                LabeledContent {
                    if model.pasteGranted {
                        Label {
                            Text(text("settings-welcome-paste-allowed"))
                        } icon: {
                            Image(systemName: "checkmark.circle.fill").foregroundStyle(.green)
                        }
                            .symbolEffect(.bounce, options: .nonRepeating, isActive: !reduceMotion)
                            .transition(.opacity)
                    } else {
                        Button(text("general-paste-open")) {
                            setup.permissions.openList { [model] in model.refreshPasteAccess() }
                        }
                        .buttonStyle(.borderedProminent)
                        .transition(.opacity)
                    }
                } label: {
                    Text(text("picker-native-settings-paste-access"))
                }
                .animation(reduceMotion ? nil : .smooth, value: model.pasteGranted)
            }
        } footer: {
            Text([text("general-paste-guide-why"), text("settings-welcome-paste-footer")].joined(separator: " "))
                .foregroundStyle(supportingInk)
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

    /// The Office step's title and line name the apps it offers.
    private var appsTitle: (title: String, line: String) {
        switch (showsOffice, obsidian.listed) {
        case (true, true): (PickerWords.text(.settingsWelcomeAppsStep), PickerWords.text(.settingsWelcomeAppsLine))
        case (false, true): (PickerWords.text(.settingsWelcomeObsidianStep), PickerWords.text(.settingsWelcomeObsidianLine))
        default: (text("settings-welcome-office-step"), text(declaration.officeLine))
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

    private var obsidianEmpty: some View {
        Section {
            if obsidian.checked {
                Text(PickerWords.text(.settingsObsidianNone)).foregroundStyle(supportingInk)
            } else {
                ProgressView().controlSize(.small).frame(maxWidth: .infinity)
            }
        } header: {
            if showsOffice { Text(PickerWords.text(.settingsObsidian)) }
        }
    }

    /// Three things to know first, each with its key.
    private var tips: some View {
        Section {
            Grid(horizontalSpacing: MacLayout.columnGap) {
                GridRow(alignment: .top) {
                    ForEach(["peek", "commands", "format"], id: \.self) { tip in
                        VStack(spacing: MacLayout.tightSpacing) {
                            PickerKeycap(glyph: text("settings-welcome-tip-\(tip)-keys"))
                                .padding(.bottom, MacLayout.tightSpacing)
                            Text(text("settings-welcome-tip-\(tip)")).fontWeight(.semibold)
                            Text(text("settings-welcome-tip-\(tip)-line")).foregroundStyle(supportingInk)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                        .multilineTextAlignment(.center)
                        .frame(maxWidth: .infinity)
                        .accessibilityElement(children: .combine)
                    }
                }
            }
            .padding(.vertical, MacLayout.spacing)
        } footer: {
            Text(text("settings-welcome-ready-footer")).foregroundStyle(supportingInk)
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

    // MARK: Intro

    /// Why Ibis, in four tiles under the bird, then what it is not.
    private var intro: some View {
        VStack(spacing: MacLayout.windowInset) {
            HStack(alignment: .top, spacing: MacLayout.columnGap) {
                ForEach(declaration.intro, id: \.self) { tile in
                    VStack(spacing: MacLayout.tightSpacing) {
                        Image(systemName: Self.symbol(tile.id))
                            .font(.title2)
                            .foregroundStyle(MacLayout.welcomeInk)
                            .frame(width: MacLayout.welcomeMark, height: MacLayout.welcomeMark)
                            .glassEffect(.regular, in: Circle())
                            .padding(.bottom, MacLayout.spacing)
                            .accessibilityHidden(true)
                        Text(text(tile.title)).fontWeight(.semibold)
                        Text(text(tile.line)).macTextStyle(.subheadline).foregroundStyle(supportingInk)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    .frame(maxWidth: .infinity)
                    .accessibilityElement(children: .combine)
                }
            }
            Text(text(declaration.introNote)).macTextStyle(.subheadline).foregroundStyle(supportingInk)
                .fixedSize(horizontal: false, vertical: true)
        }
        .macTextStyle(.body)
        .multilineTextAlignment(.center)
        .padding(.top, MacLayout.formInset)
    }

    // MARK: Features

    /// What else Ibis can do: the engine's four tiles in two roomy columns,
    /// each a symbol beside its title and a line of at most two.
    private var features: some View {
        let tiles = declaration.features
        let rows = stride(from: 0, to: tiles.count, by: 2).map { Array(tiles[$0..<min($0 + 2, tiles.count)]) }
        return Grid(alignment: .topLeading, horizontalSpacing: MacLayout.windowInset,
                    verticalSpacing: MacLayout.windowInset) {
            ForEach(rows, id: \.self) { row in
                // Titles share a baseline across the columns, whatever each symbol's height.
                GridRow(alignment: .firstTextBaseline) {
                    ForEach(row, id: \.self) { tile in
                        Label {
                            VStack(alignment: .leading, spacing: MacLayout.tightSpacing) {
                                Text(text(tile.title)).fontWeight(.semibold)
                                Text(text(tile.line)).foregroundStyle(supportingInk)
                                    .fixedSize(horizontal: false, vertical: true)
                            }
                        } icon: {
                            Image(systemName: Self.symbol(tile.id))
                                .font(.title2)
                                .foregroundStyle(MacLayout.welcomeInk)
                                .frame(width: MacLayout.iconWidth, height: MacLayout.iconWidth)
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .accessibilityElement(children: .combine)
                    }
                }
            }
        }
        .macTextStyle(.body)
        .multilineTextAlignment(.leading)
        .padding(.top, MacLayout.windowInset)
        .padding(.horizontal, MacLayout.formInset)
    }

    /// The engine names each tile and place; macOS draws it with its own symbol.
    private static func symbol(_ id: OnboardingFeatureId) -> String {
        switch id {
        case .shortcut: "keyboard"
        case .library: "books.vertical"
        case .offline: "wifi.slash"
        case .aiApps: "sparkles"
        case .peek: "eye"
        case .share: "square.and.arrow.up"
        case .check: "checkmark.seal"
        case .bibliography: "list.bullet.rectangle"
        }
    }

    // MARK: Navigation

    /// The step dots, then Back and Continue in the standard place.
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
            Button(isLast ? text("settings-welcome-try-now")
                   : setup.step == .intro ? text("settings-welcome-get-started") : text("onboarding-next")) {
                if isLast { open() } else { go(to: steps[index + 1]) }
            }
            .buttonStyle(.glassProminent)
            .keyboardShortcut(.defaultAction)
            .disabled(setup.step == .library ? !mayContinue : model.busy)
            .anchor(.systemButton, if: ReviewState.requested != nil)
        }
        .macTextStyle(.body)
        .padding([.horizontal, .bottom], MacLayout.formInset)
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

    var body: some View {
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
