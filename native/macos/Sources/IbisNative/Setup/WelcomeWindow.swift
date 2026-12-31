import AppKit
import SwiftUI

@MainActor
final class WelcomeWindow: NSWindowController, NSWindowDelegate {
    private let model: SettingsModel
    private let shortcuts: OpeningShortcuts
    private let loginItem: LoginItem
    private var needsDiscovery = true
    let setup: WelcomeSetup
    var dismissPractice: (() -> Void)?

    init(engine: EngineClient, shortcuts: OpeningShortcuts, loginItem: LoginItem, libraries: LibrarySources,
         updates: UpdateStatus?, useSource: @escaping (NSWindow, SettingsLibrarySourceId) -> Void,
         tryPractice: @escaping () -> Void,
         applied: @escaping (SettingsResult) -> Void) {
        let setup = WelcomeSetup(engine: engine)
        self.setup = setup
        let model = SettingsModel(engine: engine, libraries: libraries, updates: updates) { [weak shortcuts, setup] saved in
            setup.start(firstRun: saved.firstRun)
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
        let size = window.contentRect(forFrameRect: window.frame).size
        let host = NSHostingController(rootView: WelcomeView(
            model: model, setup: setup, shortcuts: shortcuts, loginItem: loginItem, libraries: libraries,
            useSource: { [weak window] source in if let window { useSource(window, source) } },
            advance: { [weak self] in self?.advance(practice: tryPractice) },
            close: { [weak self] in self?.close() }
        ).frame(minWidth: min(760, size.width), minHeight: min(540, size.height)))
        // The stage fills the title bar. SwiftUI supplies the minimum again on every layout.
        host.safeAreaRegions = []
        host.sizingOptions = [.minSize]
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

    func advance(practice: @escaping () -> Void) {
        setup.send(.next) { [weak self] effect in
            guard let self, window?.isVisible == true else { return }
            switch effect {
            case .none: break
            case .practice: practice()
            case .close: finished()
            case .finish:
                guard !model.busy, let place = setup.place, let state = setup.state else { return }
                model.apply(.finishWelcome(place: place.writing, practiced: state.practiced)) { [weak self] in
                    guard let self else { return }
                    let ask = Self.shouldOfferPaste(firstRun: state.firstRun, visible: window?.isVisible == true,
                                                     finished: model.saved?.firstRun == false,
                                                     enabled: model.saved?.preferences.paste == true)
                        && ReviewState.requested == nil && !OwnPreferences.forTests
                    finished()
                    PermissionHelper.shared.requestOnce(ifEnabled: ask)
                }
            }
        }
    }

    static func shouldOfferPaste(firstRun: Bool, visible: Bool, finished: Bool, enabled: Bool) -> Bool {
        firstRun && visible && finished && enabled
    }

    private func finished() {
        close()
        setup.reset()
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
    }

    func showMomentForReview(_ moment: OnboardingMomentId) {
        setup.send(.show(moment: moment))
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
        setup.returnToPage()
        setup.pause()
        needsDiscovery = true
        shortcuts.enableRegistration()
    }

    func windowDidResignKey(_ notification: Notification) { shortcuts.cancelRecording() }
    override func cancelOperation(_ sender: Any?) { close() }
    func didSave(_ saved: SettingsResult) { model.confirmSaved(saved) }
    func settingsChanged(_ saved: SettingsResult) { model.settingsChanged(saved) }

    var libraryExtensions: [String] { model.saved?.libraryExtensions ?? [] }
    func loadForReview() -> Bool { !model.busy && model.saved != nil && setup.state != nil && !model.librarySources.isEmpty }
    var reviewAnchors: [ReviewAnchor: CGRect] { setup.reviewAnchors }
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
final class WelcomeSetup: ObservableObject {
    private let engine: EngineClient
    @Published private(set) var state: WelcomeState?
    @Published private(set) var problem: String?
    private var pending: Task<Void, Never>?
    private var lastProgress: PracticeProgress?

    /// The opening is drawn locally and paused while the window is closed.
    @Published var sceneTime: Double?
    @Published private(set) var sceneStart = Date.now
    @Published private(set) var papers: [String: PickerPracticePaper] = [:]
    @Published private(set) var paperProblem: String?
    @Published private(set) var dips = 0
    var reviewAnchors: [ReviewAnchor: CGRect] = [:]
    var sampleReady = false

    init(engine: EngineClient) { self.engine = engine }

    private var declaration: Onboarding { SettingsDeclaration.onboarding }
    var opening: Bool { state?.opening ?? true }
    var firstTime: Bool? { state?.firstRun }
    var step: OnboardingMomentId { state?.moment ?? .cite }
    var moment: OnboardingMoment { declaration.moments.first { $0.id == step }! }
    var place: OnboardingPlace? { declaration.places.first { $0.id == state?.place } }
    var practising: Bool { !opening && moment.landed != nil }
    var practiceWords: String? { moment.instructions.first { $0.event == .typed }?.key }
    var landed: Bool { state?.landed == true }
    var cited: [WelcomeCitation] { state?.cited ?? [] }
    var finished: Bool { step == .style && place?.holdsKeys == true && style != place?.output }
    var output: String { state?.output ?? "apa" }
    var style: String {
        get { state?.style ?? output }
        set { send(.style(output: newValue)) }
    }
    var instruction: OnboardingInstruction? { moment.instructions.first { $0.event == state?.instruction } }

    /// Apply replies in event order, including a fast Return before the Typed reply.
    func send(_ action: WelcomeAction, animation: Animation? = nil,
              then: ((WelcomeEffect) -> Void)? = nil) {
        let previous = pending
        pending = Task { [weak self] in
            await previous?.value
            guard let self, !Task.isCancelled else { return }
            do {
                let result = try await engine.requestWelcomeStep(WelcomeRequest(action: action, state: state))
                try Task.checkCancellation()
                let landedNow = result.state.cited != cited
                if landedNow { papers.removeAll() }
                problem = nil
                withAnimation(animation) {
                    self.state = result.state
                    if result.state.question || !result.state.opening { self.sceneTime = WelcomeStage.end }
                }
                // Publishing dips starts the formatting task. It must see
                // the citation that just landed, even on its first request.
                if landedNow { dips += 1 }
                if landedNow, let entry = cited.first(where: { $0.moment == self.step }) {
                    AccessibilityNotification.Announcement(sentence(entry.text)).post()
                }
                then?(result.effect)
            } catch {
                if !Task.isCancelled { problem = pickerError(error) }
            }
        }
    }

    func settle() async { await pending?.value }

    /// Keep working previews available. A retry asks only for the missing styles.
    func formatSheet() async {
        paperProblem = nil
        let citations = cited
        guard !citations.isEmpty, let place else { return }
        var failure: String?
        for style in place.styles where papers[style.output] == nil {
            let request = PickerPracticePaperRequest(citations: citations.map(\.items), output: style.output)
            do {
                let paper = try await engine.requestPickerPracticePaper(request)
                guard !Task.isCancelled, cited == citations, self.place?.id == place.id else { return }
                papers[style.output] = paper
            } catch {
                guard !Task.isCancelled, cited == citations, self.place?.id == place.id else { return }
                failure = pickerError(error)
            }
        }
        paperProblem = failure
    }

    func start(firstRun: Bool) {
        guard state == nil, pending == nil || problem != nil else { return }
        send(.start(firstRun: firstRun, question: sceneTime == WelcomeStage.end))
    }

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
        if lastProgress != nil {
            lastProgress = nil
            send(.cancelPractice)
        }
    }

    func record(_ event: PracticeProgress) {
        guard event != lastProgress else { return }
        lastProgress = event
        switch event {
        case .opened: send(.opened)
        case .typed: send(.typed)
        case .submitted: break // Wait for the actual citation before advancing.
        }
    }

    func land(_ citation: String, _ items: [CitationItem]) {
        lastProgress = nil
        send(.land(items: items, text: citation))
    }

    func reset() {
        pending?.cancel()
        pending = nil
        lastProgress = nil
        state = nil
        papers.removeAll()
        sceneTime = nil
        start(firstRun: false)
    }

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
    let advance: () -> Void
    let close: () -> Void
    @FocusState private var focusedRow: SettingsRowId?
    @FocusState private var choosesStyle: Bool
    @FocusState private var focusedPlace: OnboardingPlaceId?
    @State private var showsMore = false
    @State private var formatAttempt = 0
    @State private var lastFocus: OnboardingPlaceId?
    @State private var dockHeight = WelcomeLayout.dockItemHeight + 2 * WelcomeLayout.dockInset
    @State private var stageSize = MacLayout.welcomeSize
    @ScaledMetric(relativeTo: .largeTitle) private var titleSize: CGFloat = 28
    @Namespace private var glass
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.accessibilityReduceTransparency) private var opaque
    @Environment(\.accessibilityVoiceOverEnabled) private var voiceOver
    @Environment(\.accessibilityShowBorders) private var showBorders
    @Environment(\.layoutDirection) private var direction
    @Environment(\.colorScheme) private var scheme
    @Environment(\.colorSchemeContrast) private var contrast

    private var declaration: Onboarding { SettingsDeclaration.onboarding }
    private func text(_ id: String) -> String { SettingsDeclaration.text(id) }
    private var onPaper: Bool { ![.library, .ready].contains(setup.step) }
    private var focus: OnboardingPlaceId {
        focusedPlace ?? lastFocus ?? setup.place?.id ?? declaration.opening.samplePlace
    }
    private var choosing: Bool { reduceMotion || voiceOver || setup.sceneTime == WelcomeStage.end }
    private func motion(_ duration: Double, bounce: Double = 0.2) -> Animation? {
        reduceMotion ? nil : .spring(duration: duration, bounce: bounce)
    }

    var body: some View {
        stage
            .background { wash.ignoresSafeArea() }
            .overlay(alignment: .top) {
                if setup.state != nil, let problem = setup.problem {
                    SettingsWarning(message: problem)
                }
            }
            .ignoresSafeArea(.container, edges: .top)
            .dynamicTypeSize((model.saved?.preferences.textSize ?? .default).dynamicTypeSize)
            .animation(reduceMotion ? nil : .smooth(duration: 0.3), value: setup.step)
            .onExitCommand(perform: close)
            .onPreferenceChange(AnchorFrames.self) { setup.reviewAnchors = $0 }
            .onAppear { shortcuts.enableRegistration() }
            .onChange(of: setup.opening) { _, opening in
                if !opening { lastFocus = nil }
            }
            .task(id: [String(setup.dips), setup.place?.id.rawValue ?? "", String(formatAttempt)]) {
                await setup.formatSheet()
            }
    }

    // MARK: The stage

    private var stage: some View {
        ZStack(alignment: .bottom) {
            if setup.state == nil {
                // The engine decides whether this is a first launch or a replay.
                if let problem = setup.problem ?? model.problem {
                    SettingsRecovery(model: model, loginItem: loginItem, problem: problem)
                        .padding(.top, WelcomeLayout.titleTop)
                } else {
                    ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            } else if setup.opening {
                TimelineView(.animation(paused: choosing || setup.sceneTime != nil)) { context in
                    let run = min(WelcomeStage.end, context.date.timeIntervalSince(setup.sceneStart))
                    WelcomeStage(time: choosing ? WelcomeStage.end : setup.sceneTime ?? run,
                                 shortcut: shortcuts.active?.label ?? text(declaration.ready[0].label),
                                 focus: focus, dockHeight: dockHeight,
                                 firstSample: setup.firstTime == true && setup.place == nil && !voiceOver,
                                 onSampleReady: { setup.sampleReady = true }, choose: choose)
                        .onChange(of: run >= WelcomeStage.end) { _, ended in
                            if ended, setup.sceneTime == nil { setup.send(.question) }
                        }
                }
                .transition(.asymmetric(insertion: .opacity, removal: .opacity.animation(.easeOut(duration: 0.18))))
            } else {
                desk.transition(.asymmetric(insertion: .identity, removal: .opacity))
            }
            if setup.state != nil {
                bar.padding(.bottom, WelcomeLayout.barBottom)
                    .environment(\.colorScheme, night && !setup.opening ? .dark : scheme)
            }
        }
        .coordinateSpace(.named("stage"))
        .onGeometryChange(for: CGSize.self, of: \.size) { stageSize = $0 }
    }

    private var night: Bool { setup.place?.id == .latex && onPaper && !setup.finished }

    private func choose(_ place: OnboardingPlace) {
        setup.send(.choose(place: place.id), animation: motion(0.55, bounce: 0.18))
    }

    /// How far the page goes on past the window.
    private static let runsOn: CGFloat = 40

    @ViewBuilder private var desk: some View {
        VStack(spacing: 0) {
            WelcomeBird(size: 56, draws: false, dips: setup.dips).padding(.top, WelcomeLayout.titleTop)
            Text(text(setup.moment.title)).font(.system(size: titleSize, weight: .semibold))
                .multilineTextAlignment(.center)
                .accessibilityAddTraits(.isHeader)
                .contentTransition(.opacity)
                .modifier(FadesIn())
                .padding(.top, DesignTokens.gapRelated)
            if onPaper, let place = setup.place {
                let width = min(700, stageSize.width - 48)
                VStack(alignment: .leading, spacing: 0) {
                    PlaceBar(place: place, finished: setup.finished)
                    ScrollView {
                        VStack(alignment: .leading, spacing: 0) {
                            PlaceHeading(place: place, finished: setup.finished)
                                .padding(.leading, WelcomeLayout.paperMargin).padding(.top, place.id == .anywhere ? DesignTokens.gapSection : WelcomeLayout.paperTop)
                            sheet.padding(.horizontal, DesignTokens.gapGroup)
                            if setup.step != .style {
                                StageLines(widths: [0.98, 0.93, 1, 0.9, 0.96, 0.5], width: width - 2 * WelcomeLayout.paperMargin)
                                    .padding(.leading, WelcomeLayout.paperMargin).padding(.top, DesignTokens.gapRelated)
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
                .clipShape(.rect(cornerRadius: WelcomeLayout.paperRadius, style: .continuous))
                .overlay { RoundedRectangle(cornerRadius: WelcomeLayout.paperRadius, style: .continuous).strokeBorder(.separator) }
                .shadow(color: .black.opacity(scheme == .dark ? 0.4 : 0.14), radius: 26, y: 14)
                .modifier(GrowsFrom(setup.step == .cite && !setup.landed
                    ? WelcomeStage.sampleFrame(in: stageSize, dockHeight: dockHeight) : nil))
                .padding(.top, DesignTokens.gapPage)
                .padding(.bottom, -Self.runsOn)
            } else {
                ScrollView { setupForm.frame(maxWidth: 600).padding(.horizontal).padding(.top, DesignTokens.gapPage).padding(.bottom, WelcomeLayout.barClearance) }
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
        GlassEffectContainer(spacing: WelcomeLayout.barGap) {
            HStack(spacing: WelcomeLayout.barGap) {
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
        Button { setup.send(.question) } label: {
            Text(text(declaration.opening.skip))
                .padding(.horizontal, DesignTokens.gapSection).padding(.vertical, DesignTokens.gapRelated)
                .contentShape(.capsule)
        }
        .buttonStyle(.plain)
        .glassEffect(.regular.interactive(), in: .capsule)
        .glassEffectID("bar", in: glass)
        .keyboardShortcut(.defaultAction)
    }

    private var dock: some View {
        let count = CGFloat(declaration.places.count)
        let space = stageSize.width - 2 * (DesignTokens.gapPage + WelcomeLayout.dockInset) - (count - 1) * DesignTokens.gapTight
        return HStack(alignment: .top, spacing: DesignTokens.gapTight) {
            ForEach(declaration.places, id: \.id) { place in
                let marked = focus == place.id
                Button { choose(place) } label: {
                    VStack(spacing: DesignTokens.gapTight) {
                        place.mark(30).accessibilityHidden(true)
                        Text(text(place.title)).macTextStyle(.callout)
                            .multilineTextAlignment(.center)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    .padding(.top, DesignTokens.gapTight)
                    .frame(width: max(0, min(112, space / count)))
                    .frame(minHeight: WelcomeLayout.dockItemHeight, alignment: .top)
                    .background(marked ? AnyShapeStyle(.quaternary) : AnyShapeStyle(.clear), in: .rect(cornerRadius: WelcomeLayout.dockItemRadius))
                    .overlay {
                        if showBorders || contrast == .increased {
                            RoundedRectangle(cornerRadius: WelcomeLayout.dockItemRadius)
                                .strokeBorder(marked ? Color.primary : Color.secondary, lineWidth: marked ? 2 : 1)
                        }
                    }
                    .contentShape(.rect(cornerRadius: WelcomeLayout.dockItemRadius))
                }
                .buttonStyle(.plain)
                .focusable()
                .focused($focusedPlace, equals: place.id)
                .accessibilityValue(Text(verbatim: marked ? place.sample.spoken : place.citation))
            }
        }
        .padding(WelcomeLayout.dockInset)
        .glassEffect(.regular.interactive(), in: .rect(cornerRadius: WelcomeLayout.dockRadius))
        .glassEffectID("bar", in: glass)
        .onGeometryChange(for: CGFloat.self, of: { $0.size.height }) { dockHeight = $0 }
        // The example, highlight and Return always follow the same keyboard choice.
        .onAppear { focusedPlace = setup.place?.id ?? declaration.opening.samplePlace }
        .onMoveCommand { direction in
            guard direction == .left || direction == .right else { return }
            let places = declaration.places.map(\.id)
            let at = places.firstIndex(of: focus) ?? 0
            let forward = (direction == .right) == (self.direction == .leftToRight)
            focusedPlace = places[min(places.count - 1, max(0, at + (forward ? 1 : -1)))]
        }
        .onKeyPress(.return) {
            guard let place = declaration.places.first(where: { $0.id == focus }) else { return .ignored }
            choose(place)
            return .handled
        }
        .onChange(of: focusedPlace) { _, place in
            if let place { lastFocus = place }
        }
    }

    @ViewBuilder private var tools: some View {
        Button { setup.send(.back, animation: motion(0.45)) } label: {
            Image(systemName: "chevron.backward").frame(width: 44, height: 44).contentShape(.circle)
        }
        .buttonStyle(.plain)
        .glassEffect(.regular.interactive(), in: .circle)
        .glassEffectID("back", in: glass)
        .accessibilityLabel(text(declaration.back))
        let words = hasWords
        HStack(spacing: WelcomeLayout.barGap) {
            if setup.step == .style {
                styles
                if let problem = setup.paperProblem {
                    Button(PickerWords.text(.tryAgain), systemImage: "exclamationmark.circle") { formatAttempt += 1 }
                        .help(problem).accessibilityHint(problem)
                }
            }
            else if setup.landed { if let line = setup.moment.landed?.line { Text(text(line)) } }
            else if let instruction = setup.instruction { say(instruction) }
            Group {
                let go = Button(action: advance) { Text(text(next)).padding(.horizontal, WelcomeLayout.wordGap) }
                // Leaving something for later is never the button that stands out.
                if later { go.buttonStyle(.borderless).tint(.primary) } else { go.buttonStyle(.borderedProminent) }
            }
            .buttonBorderShape(.capsule)
            .controlSize(.large)
            .keyboardShortcut(.defaultAction)
            .disabled(setup.step == .ready && (model.busy || shortcuts.saving || libraries.isReplacing))
            .anchor(.systemButton, if: ReviewState.requested != nil)
        }
        .padding(.leading, setup.step == .style ? DesignTokens.gapGroup : words ? WelcomeLayout.buttonInset : WelcomeLayout.barInset)
        .padding(.trailing, WelcomeLayout.barInset)
        .frame(minHeight: 44)
        .glassEffect(.regular.interactive(), in: .capsule)
        .glassEffectID("bar", in: glass)
        if setup.practising, !setup.landed, let skip = setup.moment.skip {
            Button { setup.send(.skip, animation: motion(0.45)) } label: {
                Text(text(skip)).padding(.horizontal, WelcomeLayout.buttonInset).frame(minHeight: 44).contentShape(.capsule)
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

    private func say(_ instruction: OnboardingInstruction) -> some View {
        let key = instruction.key ?? shortcuts.active?.label
        let parts = SettingsDeclaration.parts(text(key == nil ? instruction.withoutShortcut ?? instruction.title : instruction.title))
        return HStack(spacing: WelcomeLayout.wordGap) {
            if !parts.before.isEmpty { Text(parts.before.trimmingCharacters(in: .whitespaces)) }
            if let key {
                if instruction.event == .typed {
                    Text(key).fontWeight(.semibold)
                } else {
                    // A white cap would vanish on glass over white paper.
                    Text(key).fontWeight(.medium).padding(.horizontal, DesignTokens.gapRelated).padding(.vertical, WelcomeLayout.keyInset)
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
                        .keyframeAnimator(initialValue: 0.0, trigger: reduceMotion ? 0 : setup.dips) { [reduceMotion] glow, warmth in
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
        VStack(spacing: DesignTokens.gapSection) {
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
        .disabled(setup.firstTime != true)
    }

    private func card(@ViewBuilder _ content: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            Group(subviews: content()) { rows in
                ForEach(rows) { row in
                    row.frame(maxWidth: .infinity, alignment: .leading).padding(.vertical, DesignTokens.gapGroup)
                    if row.id != rows.last?.id { Divider() }
                }
            }
        }
        .labeledContentStyle(WelcomeRow())
        .padding(.horizontal, DesignTokens.gapSection)
        .padding(.vertical, DesignTokens.gapTight)
        .background(Color(nsColor: scheme == .dark ? .quaternarySystemFill : .textBackgroundColor),
                    in: RoundedRectangle(cornerRadius: DesignTokens.radiusWindow))
        .overlay { RoundedRectangle(cornerRadius: DesignTokens.radiusWindow).strokeBorder(.separator) }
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
                        libraries: libraries, focus: $focusedRow, welcomeFirstRun: setup.firstTime == true)
    }
}

/// A setting outside a form keeps its control at the far edge, as in one.
private struct WelcomeRow: LabeledContentStyle {
    func makeBody(configuration: Configuration) -> some View {
        HStack(spacing: DesignTokens.gapGroup) {
            VStack(alignment: .leading, spacing: 0) { configuration.label }
            Spacer(minLength: 0)
            configuration.content
        }
    }
}
