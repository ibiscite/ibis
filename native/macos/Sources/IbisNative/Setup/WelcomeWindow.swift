import AppKit
import SwiftUI

@MainActor
final class WelcomeWindow: NSWindowController, NSWindowDelegate {
    private let engine: EngineClient
    private let model: SettingsModel
    private let shortcuts: OpeningShortcuts
    private let loginItem: LoginItem
    private var needsDiscovery = true
    let setup = WelcomeSetup()
    var dismissPractice: (() -> Void)?

    init(engine: EngineClient, shortcuts: OpeningShortcuts, loginItem: LoginItem, libraries: LibrarySources,
         updates: UpdateStatus?, useSource: @escaping (NSWindow, SettingsLibrarySourceId) -> Void,
         tryPractice: @escaping () -> Void,
         applied: @escaping (SettingsResult) -> Void) {
        let model = SettingsModel(engine: engine, libraries: libraries, updates: updates) { [weak shortcuts, setup] saved in
            if setup.firstTime == nil { setup.firstTime = saved.firstRun }
            shortcuts?.restore(saved.shortcut, firstRun: saved.firstRun, keys: saved.keys)
            applied(saved)
        }
        self.engine = engine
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
            practice: tryPractice,
            formatSheet: { [weak self] in await self?.formatSheet() },
            finish: { [weak self] in self?.finish() },
            close: { [weak self] in self?.close() }
        ))
        host.sizingOptions = []
        window.keepSize(showing: host)
    }

    required init?(coder: NSCoder) { nil }

    override func showWindow(_ sender: Any?) {
        // Closing keeps the moment and what was done there; only finishing starts over.
        if window?.isVisible != true {
            window?.center()
            setup.play()
        }
        super.showWindow(sender)
        window?.makeKeyAndOrderFront(sender)
        refreshFacts()
    }

    func finish() {
        // Seeing the introduction again never changes how the person cites.
        if setup.firstTime == true, let place = setup.place, place.holdsKeys {
            guard !model.busy else { return }
            model.apply(.chooseWritingPlaces(places: [place.writing])) { [weak self] in self?.finished() }
        } else {
            finished()
        }
    }

    private func finished() {
        close()
        setup.reset()
    }

    /// The whole page in every style the place offers, so that a change is at once.
    private func formatSheet() async {
        guard !setup.cited.isEmpty, let place = setup.place else { return }
        let revision = setup.dips
        for style in place.styles where setup.papers[style.output] == nil {
            guard let paper = await paper(setup.cited, output: style.output) else { continue }
            guard !Task.isCancelled, setup.dips == revision, !setup.cited.isEmpty else { return }
            setup.papers[style.output] = paper
        }
    }

    private func paper(_ cited: [WelcomeSetup.Cited], output: String) async -> PickerPracticePaper? {
        try? await engine.requestPickerPracticePaper(PickerPracticePaperRequest(citations: cited.map(\.items), output: output))
    }

    var answersShortcut: Bool {
        window?.isKeyWindow == true && setup.practising && !shortcuts.recording
    }

    func practiceProgress(_ progress: PracticeProgress) {
        guard window?.isVisible == true, setup.practising else { return }
        setup.record(progress)
    }

    /// The picker already formatted this citation. Other styles can follow.
    func completePractice(_ citation: String, _ items: [CitationItem]) {
        guard setup.practising else { return }
        setup.land(citation, items)
        window?.makeKey()
        AccessibilityNotification.Announcement(setup.sentence(citation)).post()
    }

    func showMomentForReview(_ moment: OnboardingMomentId) {
        setup.show(moment)
    }

    func recordShortcut() { shortcuts.beginRecording() }

    /// Also as the window opens: behind another app it never becomes key.
    private func refreshFacts() {
        model.refreshPasteAccess()
        loginItem.refresh()
        model.read()
        // Discovery omits the chosen file. Keep this list until the window closes.
        if needsDiscovery {
            needsDiscovery = false
            model.discoverLibrary(includeFoundFiles: window?.isVisible == true)
        }
    }

    func windowDidBecomeKey(_ notification: Notification) {
        dismissPractice?()
        setup.returnToPage()
        refreshFacts()
    }

    /// Skipping the practice page must not leave the shortcut off.
    func windowWillClose(_ notification: Notification) {
        dismissPractice?()
        setup.pause()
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
        contentMinSize = NSSize(width: min(760, size.width), height: min(540, size.height))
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
    struct Cited {
        let moment: OnboardingMomentId
        let text: String
        let output: String
        let items: [CitationItem]
    }

    /// The opening scene runs until a place is chosen. A fixed time holds it still.
    @Published private(set) var opening = true
    @Published var sceneTime: Double?
    @Published private(set) var sceneStart = Date.now
    @Published private(set) var step = OnboardingMomentId.cite
    @Published private(set) var place: OnboardingPlace?
    @Published private(set) var progress: Set<PracticeProgress> = []
    @Published private(set) var cited: [Cited] = []
    @Published var papers: [String: PickerPracticePaper] = [:]
    @Published var style = "apa"
    @Published private(set) var dips = 0
    private var history: [OnboardingMomentId] = []
    /// Whether Ibis was new as the introduction opened. Choosing a library ends the first run.
    var firstTime: Bool?

    private static var moments: [OnboardingMoment] { SettingsDeclaration.onboarding.moments }
    var moment: OnboardingMoment { Self.moments.first { $0.id == step }! }
    var practising: Bool { !opening && moment.landed != nil }
    var practiceWords: String? { moment.instructions.first { $0.event == .typed }?.key }
    var landed: Bool { cited.contains { $0.moment == step } }
    /// The page shows the finished paper, not the keys its file holds.
    var finished: Bool { step == .style && place?.holdsKeys == true && style != place?.output }
    var output: String { step == .style ? style : place?.output ?? "apa" }

    /// What the person does next in practice.
    var instruction: OnboardingInstruction? {
        let event: PracticeProgress = progress.contains(.typed) ? .submitted : progress.contains(.opened) ? .typed : .opened
        return moment.instructions.first { $0.event == event }
    }

    /// The opening starts as its window appears, and only once.
    func play() {
        guard opening, sceneTime != WelcomeStage.end else { return }
        sceneStart = Date.now.addingTimeInterval(-(sceneTime ?? 0))
        sceneTime = nil
    }

    func pause() {
        if opening, sceneTime == nil {
            sceneTime = min(WelcomeStage.end, Date.now.timeIntervalSince(sceneStart))
        }
    }

    func returnToPage() {
        if practising && !landed { progress.removeAll() }
    }

    func choose(_ place: OnboardingPlace) {
        sceneTime = WelcomeStage.end
        self.place = place
        style = place.output
        opening = false
    }

    func next() {
        guard let index = Self.moments.firstIndex(where: { $0.id == step }), index + 1 < Self.moments.count else { return }
        go(Self.moments[index + 1].id)
    }

    func go(_ target: OnboardingMomentId) {
        history.append(step)
        progress.removeAll()
        step = target
    }

    /// Before the first step stands the choice of a place.
    func back() {
        progress.removeAll()
        if let last = history.popLast() { step = last } else { opening = true }
    }

    func skip() { go(.library) }

    func show(_ id: OnboardingMomentId) {
        if let first = place ?? SettingsDeclaration.onboarding.places.first(where: { $0.id == .word }) { choose(first) }
        step = id
    }

    func record(_ event: PracticeProgress) {
        if event == .opened { progress.removeAll() }
        progress.insert(event)
    }

    /// The page's citations once this one lands: citing again replaces.
    func land(_ citation: String, _ items: [CitationItem]) {
        let entry = Cited(moment: step, text: citation, output: output, items: items)
        let others = cited.filter { $0.moment != step }
        cited = step == .cite ? [entry] + others : others + [entry]
        papers.removeAll()
        dips += 1
    }

    func reset() {
        history.removeAll()
        step = .cite
        progress.removeAll()
        place = nil
        cited.removeAll()
        papers.removeAll()
        opening = true
        sceneTime = nil
        firstTime = false
    }

    var reviewAnchors: [PickerStore.Anchor: CGRect] = [:]

    func sentence(_ citation: String) -> String {
        SettingsDeclaration.text(moment.sentence ?? "", citation)
    }
}

private struct WelcomeView: View {
    @ObservedObject var model: SettingsModel
    @ObservedObject var setup: WelcomeSetup
    @ObservedObject var shortcuts: OpeningShortcuts
    @ObservedObject var loginItem: LoginItem
    @ObservedObject var libraries: LibrarySources
    let useSource: (SettingsLibrarySourceId) -> Void
    let practice: () -> Void
    let formatSheet: () async -> Void
    let finish: () -> Void
    let close: () -> Void
    @FocusState private var focusedRow: SettingsRowId?
    @FocusState private var choosesStyle: Bool
    @FocusState private var focusedPlace: OnboardingPlaceId?
    @State private var showsMore = false
    @State private var hovered: OnboardingPlaceId?
    /// The page in the middle: the one last pointed at.
    @State private var focus: OnboardingPlaceId?
    @State private var stageSize = MacLayout.welcomeSize
    @ScaledMetric(relativeTo: .largeTitle) private var titleSize: CGFloat = 28
    @Namespace private var glass
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.accessibilityReduceTransparency) private var opaque
    @Environment(\.accessibilityVoiceOverEnabled) private var voiceOver
    @Environment(\.colorScheme) private var scheme
    @Environment(\.colorSchemeContrast) private var contrast

    private var declaration: Onboarding { SettingsDeclaration.onboarding }
    private func text(_ id: String) -> String { SettingsDeclaration.text(id) }
    private var onPaper: Bool { ![.library, .ready].contains(setup.step) }
    private var choosing: Bool { reduceMotion || voiceOver || setup.sceneTime == WelcomeStage.end }
    private func motion(_ duration: Double, bounce: Double = 0.2) -> Animation? {
        reduceMotion ? nil : .spring(duration: duration, bounce: bounce)
    }

    var body: some View {
        stage
            .background { wash.ignoresSafeArea() }
            .ignoresSafeArea(.container, edges: .top)
            .dynamicTypeSize((model.saved?.preferences.textSize ?? .default).dynamicTypeSize)
            .animation(reduceMotion ? nil : .smooth(duration: 0.3), value: setup.step)
            .onExitCommand(perform: close)
            .onPreferenceChange(AnchorFrames.self) { setup.reviewAnchors = $0 }
            .onAppear { shortcuts.enableRegistration() }
            .onChange(of: setup.opening) { _, opening in
                if opening {
                    focus = setup.place?.id
                    hovered = nil
                }
            }
            .task(id: [String(setup.dips), setup.place?.id.rawValue ?? ""]) { await formatSheet() }
    }

    // MARK: The stage

    private var stage: some View {
        ZStack(alignment: .bottom) {
            if setup.opening {
                TimelineView(.animation(paused: choosing || setup.sceneTime != nil)) { context in
                    let run = min(WelcomeStage.end, context.date.timeIntervalSince(setup.sceneStart))
                    WelcomeStage(time: choosing ? WelcomeStage.end : setup.sceneTime ?? run,
                                 shortcut: shortcuts.active?.label ?? text(declaration.shortcut.label),
                                 hovered: hovered, focus: focus, choose: choose, hover: { hovered = $0 })
                        .onChange(of: run >= WelcomeStage.end) { _, ended in
                            if ended, setup.sceneTime == nil { setup.sceneTime = WelcomeStage.end }
                        }
                }
                .transition(.asymmetric(insertion: .opacity, removal: .opacity.animation(.easeOut(duration: 0.18))))
            } else {
                desk.transition(.asymmetric(insertion: .identity, removal: .opacity))
            }
            bar.padding(.bottom, 26)
                .environment(\.colorScheme, night && !setup.opening ? .dark : scheme)
        }
        .coordinateSpace(.named("stage"))
        .onGeometryChange(for: CGSize.self, of: \.size) { stageSize = $0 }
    }

    private var night: Bool { setup.place?.id == .latex && onPaper && !setup.finished }

    private func choose(_ place: OnboardingPlace) {
        withAnimation(motion(0.55, bounce: 0.18)) { setup.choose(place) }
    }

    /// How far the page goes on past the window.
    private static let runsOn: CGFloat = 40

    @ViewBuilder private var desk: some View {
        VStack(spacing: 0) {
            WelcomeBird(size: 56, draws: false, dips: setup.dips).padding(.top, 34)
            Text(text(setup.moment.title)).font(.system(size: titleSize, weight: .semibold))
                .multilineTextAlignment(.center)
                .accessibilityAddTraits(.isHeader)
                .contentTransition(.opacity)
                .modifier(FadesIn())
                .padding(.top, 10)
            if onPaper, let place = setup.place {
                let width = min(700, stageSize.width - 48)
                VStack(alignment: .leading, spacing: 0) {
                    PlaceBar(place: place, finished: setup.finished)
                    ScrollView {
                        VStack(alignment: .leading, spacing: 0) {
                            PlaceHeading(place: place, finished: setup.finished)
                                .padding(.leading, 40).padding(.top, place.id == .anywhere ? 18 : 26)
                            sheet.padding(.horizontal, 12)
                            if setup.step != .style {
                                StageLines(widths: [0.98, 0.93, 1, 0.9, 0.96, 0.5], width: width - 80)
                                    .padding(.leading, 40).padding(.top, 8)
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    .scrollBounceBehavior(.basedOnSize)
                    .contentMargins(.bottom, 90 + Self.runsOn, for: .scrollContent)
                }
                .frame(width: width)
                .background(PlaceBar.paper(place, scheme, finished: setup.finished))
                .environment(\.colorScheme, night ? .dark : scheme)
                .clipShape(.rect(cornerRadius: 26, style: .continuous))
                .overlay { RoundedRectangle(cornerRadius: 26, style: .continuous).strokeBorder(.separator) }
                .shadow(color: .black.opacity(scheme == .dark ? 0.4 : 0.14), radius: 26, y: 14)
                .modifier(GrowsFrom(setup.step == .cite && !setup.landed
                    ? WelcomeStage.frame(of: place.id, focus: focus, in: stageSize) : nil))
                .padding(.top, 24)
                .padding(.bottom, -Self.runsOn)
            } else {
                ScrollView { setupForm.frame(maxWidth: 600).padding(.horizontal).padding(.top, 24).padding(.bottom, 110) }
                    .id(setup.step)
                    .scrollBounceBehavior(.basedOnSize)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        // A narrow window has no room for papers beside the rows.
        .background { if !onPaper, stageSize.width >= 860 { StageShelf().transition(.opacity) } }
    }

    /// The one floating layer: it becomes what the moment needs.
    private var bar: some View {
        GlassEffectContainer(spacing: 14) {
            HStack(spacing: 14) {
                if setup.opening {
                    if choosing { dock } else { skipScene }
                } else {
                    tools
                }
            }
        }
        .animation(motion(0.45), value: choosing)
        .animation(motion(0.45), value: setup.landed)
    }

    private var skipScene: some View {
        Button { setup.sceneTime = WelcomeStage.end } label: {
            Text(text(declaration.opening.skip))
                .padding(.horizontal, 20).padding(.vertical, 10)
                .contentShape(.capsule)
        }
        .buttonStyle(.plain)
        .glassEffect(.regular.interactive(), in: .capsule)
        .glassEffectID("bar", in: glass)
        .keyboardShortcut(.defaultAction)
    }

    private var dock: some View {
        HStack(spacing: 2) {
            ForEach(declaration.places, id: \.id) { place in
                let marked = (hovered ?? focus ?? focusedPlace) == place.id
                Button { choose(place) } label: {
                    VStack(spacing: 5) {
                        place.mark(30).accessibilityHidden(true)
                        Text(text(place.title)).font(.caption).lineLimit(2).multilineTextAlignment(.center)
                    }
                    .frame(width: min(104, (stageSize.width - 48) / CGFloat(declaration.places.count)))
                    .frame(minHeight: 58)
                    .background(marked ? AnyShapeStyle(.quaternary) : AnyShapeStyle(.clear), in: .rect(cornerRadius: 20))
                    .contentShape(.rect(cornerRadius: 20))
                }
                .buttonStyle(.plain)
                .focusable()
                .focused($focusedPlace, equals: place.id)
                .focusEffectDisabled()
                .onHover { inside in
                    withAnimation(motion(0.4)) {
                        hovered = inside ? place.id : nil
                        if inside { focusedPlace = place.id }
                    }
                }
            }
        }
        .padding(6)
        .glassEffect(.regular.interactive(), in: .rect(cornerRadius: 26))
        .glassEffectID("bar", in: glass)
        // The arrows go through the pages, and Return opens the one in the middle.
        .onAppear {
            hovered = nil
            focusedPlace = setup.place?.id ?? .word
        }
        .onMoveCommand { direction in
            guard direction == .left || direction == .right else { return }
            let places = declaration.places.map(\.id)
            let at = places.firstIndex(of: focus ?? focusedPlace ?? places[0]) ?? 0
            hovered = nil
            focusedPlace = places[min(places.count - 1, max(0, at + (direction == .left ? -1 : 1)))]
        }
        .onKeyPress(.return) {
            guard let place = declaration.places.first(where: { $0.id == (hovered ?? focus ?? focusedPlace) }) else { return .ignored }
            choose(place)
            return .handled
        }
        .onChange(of: focusedPlace) { _, place in
            guard let place else { return }
            withAnimation(motion(0.4)) { focus = place }
        }
    }

    @ViewBuilder private var tools: some View {
        Button { withAnimation(motion(0.45)) { setup.back() } } label: {
            Image(systemName: "chevron.backward").frame(width: 44, height: 44).contentShape(.circle)
        }
        .buttonStyle(.plain)
        .glassEffect(.regular.interactive(), in: .circle)
        .glassEffectID("back", in: glass)
        .accessibilityLabel(text(declaration.back))
        let words = hasWords
        HStack(spacing: 14) {
            if setup.step == .style { styles }
            else if setup.landed { if let line = setup.moment.landed?.line { Text(text(line)) } }
            else if let instruction = setup.instruction { say(instruction) }
            Group {
                let go = Button(action: goOn) { Text(text(next)).padding(.horizontal, 6) }
                // Leaving something for later is never the button that stands out.
                if later { go.buttonStyle(.borderless).tint(.primary) } else { go.buttonStyle(.borderedProminent) }
            }
            .buttonBorderShape(.capsule)
            .controlSize(.large)
            .keyboardShortcut(.defaultAction)
            .disabled(setup.step == .ready && (model.busy || shortcuts.saving || libraries.isReplacing))
            .anchor(.systemButton, if: ReviewState.requested != nil)
        }
        .padding(.leading, setup.step == .style ? 10 : words ? 20 : 7)
        .padding(.trailing, 7)
        .frame(minHeight: 44)
        .glassEffect(.regular.interactive(), in: .capsule)
        .glassEffectID("bar", in: glass)
        if setup.practising, !setup.landed, let skip = setup.moment.skip {
            Button { withAnimation(motion(0.45)) { setup.skip() } } label: {
                Text(text(skip)).padding(.horizontal, 18).frame(minHeight: 44).contentShape(.capsule)
            }
            .buttonStyle(.plain)
            .glassEffect(.regular.interactive(), in: .capsule)
            .glassEffectID("skip", in: glass)
        }
    }

    private var hasWords: Bool {
        setup.practising && (!setup.landed || setup.moment.landed?.line != nil)
    }

    private var later: Bool { setup.step == .library && libraries.saved == nil }

    private var next: String {
        let moment = setup.moment
        if setup.practising, setup.landed { return moment.landed?.next ?? moment.next }
        if later { return moment.skip ?? moment.next }
        return moment.next
    }

    private func goOn() {
        if setup.practising && !setup.landed { practice() }
        else if setup.step == .ready { finish() }
        else { setup.next() }
    }

    private func say(_ instruction: OnboardingInstruction) -> some View {
        let key = instruction.key ?? shortcuts.active?.label
        let parts = SettingsDeclaration.parts(text(key == nil ? instruction.withoutShortcut ?? instruction.title : instruction.title))
        return HStack(spacing: 6) {
            if !parts.before.isEmpty { Text(parts.before.trimmingCharacters(in: .whitespaces)) }
            if let key {
                if instruction.event == .typed {
                    Text(key).fontWeight(.semibold)
                } else {
                    // A white cap would vanish on glass over white paper.
                    Text(key).fontWeight(.medium).padding(.horizontal, 7).padding(.vertical, 2)
                        .background(.quaternary, in: .rect(cornerRadius: DesignTokens.radiusSmall))
                }
            }
            if !parts.after.isEmpty { Text(parts.after.trimmingCharacters(in: .whitespaces)) }
        }
        .accessibilityElement(children: .combine)
    }

    private var wash: some View {
        let dark = scheme == .dark
        return Color(nsColor: .windowBackgroundColor)
            .overlay {
                if !opaque && contrast != .increased {
                    LinearGradient(colors: [dark ? Color.ibisScarletOnDark : Color.ibisScarlet, .clear],
                                   startPoint: .top, endPoint: UnitPoint(x: 0.5, y: 0.62))
                        .keyframeAnimator(initialValue: 0.0, trigger: setup.dips) { glow, warmth in
                            glow.opacity((dark ? 0.13 : 0.10) + (reduceMotion ? 0 : warmth))
                        } keyframes: { _ in
                            KeyframeTrack {
                                CubicKeyframe(0.10, duration: 0.2)
                                CubicKeyframe(0, duration: 0.9)
                            }
                        }
                }
            }
    }

    @ViewBuilder private var setupForm: some View {
        let moment = setup.moment
        VStack(spacing: 16) {
            if let line = moment.line {
                Text(text(line)).font(.title3).foregroundStyle(supportingInk).multilineTextAlignment(.center)
            }
            if setup.step == .library {
                if model.librarySources.isEmpty {
                    Button(text(declaration.choose)) { useSource(.file) }
                } else {
                    card { choices }
                }
                if let problem = libraries.replacementMessage { SettingsWarning(message: problem) }
            } else {
                if let place = setup.place {
                    Text(text(place.line)).font(.callout).foregroundStyle(supportingInk).multilineTextAlignment(.center)
                }
                card { ForEach(declaration.ready + (setup.place?.setup ?? []), id: \.id) { settingsRow($0) } }
            }
            if let problem = model.problem { SettingsWarning(message: problem) }
        }
    }

    private func card(@ViewBuilder _ content: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            Group(subviews: content()) { rows in
                ForEach(rows) { row in
                    row.frame(maxWidth: .infinity, alignment: .leading).padding(.vertical, 11)
                    if row.id != rows.last?.id { Divider() }
                }
            }
        }
        .labeledContentStyle(CardRow())
        .padding(.horizontal, 16)
        .padding(.vertical, 3)
        .background(Color(nsColor: scheme == .dark ? .quaternarySystemFill : .textBackgroundColor),
                    in: RoundedRectangle(cornerRadius: 16))
        .overlay { RoundedRectangle(cornerRadius: 16).strokeBorder(.separator) }
    }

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
        return Section {
            Group {
                if let saved = unmatched {
                    WelcomeSourceRow(title: saved.name, line: "", selected: saved) {}
                }
                sources(model.librarySources.filter(\.first))
                FoundLibraryRows(model: model, libraries: libraries, welcomeRange: 0..<limit)
                sources(model.librarySources.filter { !$0.first && !declaration.secondarySources.contains($0.id) })
                if !otherSources.isEmpty || model.foundLibraries.count > limit {
                    moreSources(from: limit)
                }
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
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .popover(isPresented: $showsMore) {
            Form {
                FoundLibraryRows(model: model, libraries: libraries, welcomeRange: limit..<Int.max) { showsMore = false }
                sources(otherSources)
            }
            .formStyle(.grouped)
            .frame(width: 400, height: 300)
        }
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

    // MARK: The sheet

    private var sheet: some View {
        let paper = setup.papers[setup.output]
        let lines: [CitedWords.Line] = declaration.moments.compactMap { entry in
            guard let sentence = entry.sentence else { return nil }
            let index = setup.cited.firstIndex { $0.moment == entry.id }
            guard index != nil || entry.id == setup.step else { return nil }
            let citation = index.flatMap { at -> String? in
                if let paper, paper.citations.indices.contains(at) { return paper.citations[at] }
                let cited = setup.cited[at]
                return cited.output == setup.output ? cited.text : nil
            }
            return .init(sentence: text(sentence), citation: citation, current: entry.id == setup.step)
        }
        return WelcomeSheet(lines: lines, references: setup.step == .style ? paper?.references ?? [] : [],
                            design: setup.finished ? .serif : setup.place?.design ?? .serif,
                            choosesStyle: setup.step == .style, dips: setup.dips)
    }

    private var styles: some View {
        let picker = Picker(text(setup.moment.title), selection: $setup.style.animation(reduceMotion ? nil : .smooth(duration: 0.3))) {
            ForEach(setup.place?.styles ?? [], id: \.output) { style in
                Text(text(style.title)).tag(style.output).disabled(setup.papers[style.output] == nil)
            }
        }
        return ViewThatFits(in: .horizontal) {
            picker.pickerStyle(.segmented).fixedSize()
            picker.pickerStyle(.menu)
        }
        .labelsHidden()
        .focused($choosesStyle)
        .onAppear { choosesStyle = true }
    }

    private func settingsRow(_ row: SettingsRow) -> some View {
        SettingsRowView(row: row, model: model, shortcuts: shortcuts, loginItem: loginItem,
                        libraries: libraries, reloadLibrary: {}, focus: $focusedRow, offersReset: false)
    }
}

/// A setting outside a form keeps its control at the far edge, as in one.
private struct CardRow: LabeledContentStyle {
    func makeBody(configuration: Configuration) -> some View {
        HStack(spacing: DesignTokens.gapGroup) {
            VStack(alignment: .leading, spacing: 0) { configuration.label }
            Spacer(minLength: 0)
            configuration.content
        }
    }
}
