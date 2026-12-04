import AppKit
import CIbisNative
import Combine
import SwiftUI

/// The picker's one store. The engine's session owns the citation: the
/// results, the highlighted row, the references added and what Return
/// delivers arrive in `state` (decision 0066). The store keeps only what is
/// the shell's own: the field's text, the window, Peek, the details popover,
/// focus and the keys.
@MainActor
final class PickerStore: ObservableObject {
    /// Where controls sit, so menus open at them; the glyph and the first
    /// row's icon and title let review shots check the grid.
    enum Anchor: Hashable { case format, citation, actions, glyph, query, rowIcon, rowTitle, selectedRow, results, status, delivery }

    // From the engine.
    @Published private(set) var catalog: PickerOpenResult?
    @Published private(set) var state: PickerState?
    @Published private(set) var formExamples: [FormOption] = []

    // The shell's own.
    @Published private(set) var query = ""
    @Published private(set) var practicing = false
    @Published private(set) var practiceResult: PickerPracticeResult?
    @Published private(set) var isOpening = false
    @Published private(set) var isDelivering = false
    @Published private(set) var isChangingFormat = false
    private enum Failure {
        case operation(Error)
        case libraryChoice(LibrarySources)
        case copy

        @MainActor var text: String? {
            switch self {
            case .operation(let error): pickerError(error)
            case .libraryChoice(let libraries): libraries.replacementProblem
            case .copy: PickerWords.text(.copyFailed)
            }
        }
    }

    @Published private var failure: Failure?
    private var shownPrompt: (UInt64, NoticePrompt)?
    private var availableNoticeOffers: [NoticePrompt] = []
    private var completedNoticeDeliveries: UInt64?
    var performNoticeOffer: ((NoticePrompt) -> Void)?
    /// The reference whose page and details are open in the popover.
    @Published private(set) var editing: ItemRef?
    @Published private(set) var peek: ItemRef?
    @Published private(set) var libraryChooser: PickerLibraryChooser?
    private enum SourceRequest: Equatable {
        case highlight(ItemRef)
        case choose(UInt64)
    }
    private var sourceRequest: SourceRequest?
    @Published private(set) var numbers = false
    @Published private var resultsOffset: CGFloat = 0
    private var previousResultsHeight: CGFloat?
    @Published private(set) var isKey = false
    /// While Option is held, Return copies; the delivery button says so.
    @Published private(set) var optionHeld = false
    @Published private(set) var pasteDecision: IbisDelivery?
    /// Requests a scroll when keyboard navigation or a resumed draft needs to reveal a row.
    @Published private(set) var revealRequest: CGFloat?
    @Published var appearance: Appearance = .system
    @Published var density: Density = .compact
    @Published var searchGlyph: SearchGlyph = .bird
    @Published var textPercent = 100

    var anchors: [Anchor: CGRect] = [:]
    var choosingLibrary = false
    var file: URL?
    weak var panel: PickerPanel?
    weak var searchField: NSTextField?
    weak var locatorField: NSTextField?
    /// A paste was copied instead for want of access; the app asks once.
    var needsPasteAccess: (() -> Void)?
    /// A citation reached the app: the menu bar item nods.
    var didDeliver: (() -> Void)?
    /// The citation was copied rather than pasted; the text says what to do next.
    var didCopy: ((String) -> Void)?
    /// Review shots name an invented app instead of the one in front.
    var pinnedDestination: (name: String, icon: NSImage?, decision: IbisDelivery)?

    private enum HiddenDraft {
        case empty
        case unconfirmed
        case retained(until: Date)
    }

    private let engine: EngineClient
    private let openPicker: (PickerOpenRequest) async throws -> PickerOpenResult
    private let loginOffer: LoginOffer?
    private let beginCitationWrite: () -> ((PickerDeliverResult) -> UInt32)?
    private let acknowledgeNoticeShown: (PickerIntent) async throws -> Void
    private let now: () -> Date
    private lazy var practiceEngine = engine.practiceConnection()
    private var discoveredZotero: ZoteroPresence?
    private var hasPreviousZotero = false
    private let nativePasteDecision: (Int32, Bool, Bool) -> IbisDelivery
    private(set) var openingGeneration: UInt64 = 0
    private var opening: PickerOpenRequest?
    private var openingTask: Task<Void, Never>?
    private(set) var dismissal: Task<Void, Never>?
    private var pendingDismissals = 0
    private var hiddenDraft = HiddenDraft.empty
    private var outbox: [PickerIntent] = []
    private var pump: Task<Void, Never>?
    /// Return pressed before the engine caught up, bound to the query it was
    /// pressed on and the highlight on screen for that query, if any. It runs
    /// once, when that query settles; any new input drops it.
    private var pendingReturn: (copyOnly: Bool, query: String, shown: IbisDelivery?, seen: ItemRef?)?
    /// Each reference's details as last sent, until that intent's own reply
    /// arrives, so an older reply never overwrites what is being typed.
    private var sentDetails: [ItemRef: PickerDetails] = [:]
    /// A locator kind chosen while the value is still blank: nothing is sent yet.
    private var chosenKind: [ItemRef: LocatorTerm] = [:]
    private var delivery: UUID?
    private var targetName: String?
    private var targetPID: Int32?
    private var pasteTargetChanged = false
    private var selectionSearch: String?
    @Published private(set) var selectionSeed = false
    private var editedDuringOpen = false
    private var copyPreservingSelection = false
    private var hasTemporaryTextSize = false
    private let announcer = PickerAnnouncer()
    private var formsTask: Task<Void, Never>?
    private var removalTask: Task<Void, Never>?

    init(engine: EngineClient, file: URL? = nil, loginOffer: LoginOffer? = nil,
         openPicker: ((PickerOpenRequest) async throws -> PickerOpenResult)? = nil,
         writeCitation: ((PickerDeliverResult) -> UInt32)? = nil,
         acknowledgeNoticeShown: ((PickerIntent) async throws -> Void)? = nil,
         now: @escaping () -> Date = Date.init,
         nativePasteDecision: @escaping (Int32, Bool, Bool) -> IbisDelivery = ibis_native_paste_decision) {
        self.engine = engine
        self.openPicker = openPicker ?? engine.open
        self.loginOffer = loginOffer
        if let writeCitation {
            self.beginCitationWrite = { writeCitation }
        } else {
            self.beginCitationWrite = Self.beginNativeCitationWrite
        }
        self.acknowledgeNoticeShown = acknowledgeNoticeShown ?? { _ = try await engine.act($0) }
        self.now = now
        self.file = file
        self.nativePasteDecision = nativePasteDecision
    }

    // MARK: What the views read

    var scale: CGFloat { CGFloat(textPercent) / 100 }
    var sections: [PickerSection] { state?.sections ?? [] }
    var rows: [PickerRow] { sections.flatMap(\.rows) }
    var highlight: ItemRef? { state?.highlight }
    var resumed: String? { isOpening ? nil : state?.resumed }
    var citation: [PickerEntry] { practicing ? [] : state?.citation ?? [] }
    var added: [PickerEntry] { citation.filter(\.added) }
    var libraryReady: Bool { catalog?.libraries.first?.condition == .ready }
    var settled: Bool { pump == nil && outbox.isEmpty && state?.query == query && !isOpening }
    var returnPending: Bool { pendingReturn != nil }

    // A hidden picker may still hold work that exists only in the warm engine.
    var canRestartForUpdate: Bool {
        guard opening == nil, !isDelivering, !choosingLibrary, pendingDismissals == 0 else { return false }
        return switch hiddenDraft {
        case .empty: true
        case .unconfirmed: false
        case let .retained(until): now() >= until
        }
    }

    func entry(_ item: ItemRef) -> PickerEntry? { citation.first { $0.row.id == item } }
    func isAdded(_ item: ItemRef) -> Bool { added.contains { $0.row.id == item } }

    var screen: PickerScreen? { state?.screen }
    var formatScope: PickerFormatScope? { state?.formatScope }

    private var showsPaste: Bool {
        !optionHeld && screen?.paste == true && (pinnedDestination?.decision ?? pasteDecision) == IbisPasted
    }

    var needsLibraryChoice: Bool { state?.preview?.alternative?.outcome == .chooseLibrary }

    var deliveryTitle: String {
        (showsPaste ? screen?.barTitle : action(.copy)?.label) ?? ""
    }

    var deliveryShortTitle: String {
        (showsPaste || needsLibraryChoice ? screen?.barShortTitle : screen?.copyShortTitle) ?? ""
    }

    var deliveryKey: String? { key(for: optionHeld ? .copy : .deliver)?.glyph }

    /// The captured application's icon is a native effect.
    var destinationIcon: NSImage? {
        guard showsPaste, !needsLibraryChoice else { return nil }
        if let pinnedDestination { return pinnedDestination.icon }
        guard let targetPID, let app = NSRunningApplication(processIdentifier: targetPID) else { return nil }
        return app.icon
    }

    var showsList: Bool { !rows.isEmpty }
    var showsFooter: Bool { libraryReady }
    var searchNeedsLibrary: Bool { !isOpening && !practicing && !libraryReady }

    /// Native failures that cannot be included in an engine reply.
    var clientProblem: String? { failure?.text }

    var engineNotice: PickerNotice? {
        guard clientProblem == nil, let notice = state?.notice else { return nil }
        return optionHeld && notice.kind == .copy ? nil : notice
    }

    var hasNotice: Bool { engineNotice != nil || clientProblem != nil }

    func noticeShown(_ notice: PickerNotice) {
        guard let prompt = notice.prompt, prompt != .shorthandTip,
              shownPrompt?.0 != notice.opening || shownPrompt?.1 != prompt else { return }
        shownPrompt = (notice.opening, prompt)
    }

    private func takeShownNotice() -> PickerIntent? {
        guard let (opening, prompt) = shownPrompt else { return nil }
        shownPrompt = nil
        return .noticeFeedback(feedback: .shown, opening: opening, prompt: prompt)
    }

    private func acknowledgeShownNoticeAfterDelivery() {
        guard let shown = takeShownNotice() else { return }
        let previous = dismissal
        dismissal = Task { [acknowledgeNoticeShown] in
            await previous?.value
            try? await acknowledgeNoticeShown(shown)
        }
    }

    func actOnNotice(_ notice: PickerNotice) {
        let focusedFooter = panel?.keyboardFocus?.wrappedValue.map { control in
            if case .notice = control { return false }
            return true
        } ?? false
        defer {
            if notice.status?.fix != .reloadLibrary || !focusedFooter { restoreSearchFocus() }
        }
        switch notice.action {
        case .fix:
            if let status = notice.status { runFix(status) }
        case .startOver: startOver()
        case .respond:
            if let prompt = notice.prompt {
                send(.noticeFeedback(feedback: .answered, opening: notice.opening, prompt: prompt))
            }
        case nil: break
        }
    }

    func dismissNotice(_ notice: PickerNotice) {
        guard let prompt = notice.prompt else { return }
        send(.noticeFeedback(feedback: .dismissed, opening: notice.opening, prompt: prompt))
        restoreSearchFocus()
    }

    func offerNotices(_ offers: [NoticePrompt], completedDeliveries: UInt64) {
        availableNoticeOffers = offers
        completedNoticeDeliveries = completedDeliveries
        updateNoticeContext()
    }

    private func updateNoticeContext() {
        guard opening != nil, libraryReady, !isOpening, !practicing else { return }
        let deliveries = completedNoticeDeliveries ?? loginOffer?.completedDeliveries ?? 0
        send(.noticeContext(completedDeliveries: deliveries, offers: availableNoticeOffers, tip: false))
    }

    private func upperBands(_ grid: PickerGrid) -> CGFloat {
        grid.header + (state?.readsAs == nil ? 0 : grid.hint)
    }

    private func lowerBands(_ grid: PickerGrid) -> CGFloat {
        (hasNotice ? grid.status : 0) + (showsFooter || practicing ? 1 + grid.footer : 0)
    }

    /// The panel's height follows its content, as Spotlight's does.
    func height(_ grid: PickerGrid) -> CGFloat {
        var height = upperBands(grid) + lowerBands(grid)
        if libraryChooser != nil { height += 1 + chooserHeight(grid) }
        else if let empty = screen?.empty { height += 1 + emptyHeight(empty.kind, grid: grid) }
        else if showsList { height += 1 + resultsLayout(in: .zero, grid: grid).preferredHeight }
        return ceil(height)
    }

    private func chooserHeight(_ grid: PickerGrid) -> CGFloat {
        grid.heading + (grid.row(density) + 1) * CGFloat(min(libraryChooser?.choice.candidates.count ?? 0, 6))
    }

    func chooserViewport(in size: CGSize, grid: PickerGrid) -> CGFloat {
        min(chooserHeight(grid), max(0, size.height - upperBands(grid) - 1 - lowerBands(grid)))
    }

    private func emptyHeight(_ state: PickerEmptyKind, grid: PickerGrid) -> CGFloat {
        if state == .noMatches, let previousResultsHeight { return previousResultsHeight * grid.s }
        return grid.empty
    }

    func emptyViewport(_ state: PickerEmptyKind, in size: CGSize, grid: PickerGrid) -> CGFloat {
        min(emptyHeight(state, grid: grid), max(0, size.height - upperBands(grid) - 1 - lowerBands(grid)))
    }

    func resultsLayout(in size: CGSize, grid: PickerGrid, offset: CGFloat? = nil) -> PickerResultsLayout {
        PickerResultsLayout(sections: sections, grid: grid, density: density, window: size,
                            top: upperBands(grid) + 1, bottom: lowerBands(grid), offset: offset ?? resultsOffset)
    }

    var resultsLayout: PickerResultsLayout { currentLayout() }

    /// A second arrow can arrive before SwiftUI draws the preceding reveal.
    var navigationLayout: PickerResultsLayout { currentLayout(offset: revealRequest) }

    private func currentLayout(offset: CGFloat? = nil) -> PickerResultsLayout {
        resultsLayout(in: panel?.frame.size ?? .zero, grid: PickerGrid(s: scale), offset: offset)
    }

    // MARK: Opening and closing

    func capturePolicy(_ request: PickerCapturePolicyRequest) async -> PasteChoice? {
        await dismissal?.value
        return try? await engine.capturePolicy(request)
    }

    /// Opens for the app in front. `capture` reads its site and, once, the
    /// short text selected there, which becomes the search (K5).
    func present(app: String?, name: String? = nil, pid: Int32? = nil, identity: String? = nil,
                 capture: () -> (site: String?, selection: String?) = { (nil, nil) }) {
        dismiss()
        previousResultsHeight = nil
        let (site, selection) = capture()
        if let loginOffer {
            availableNoticeOffers = loginOffer.canRegister() ? [.openAtLogin] : []
            completedNoticeDeliveries = nil
        }
        selectionSearch = selection
        copyPreservingSelection = false
        query = ""
        state = nil
        failure = nil
        targetName = name
        targetPID = pid
        pasteTargetChanged = false
        pasteDecision = nil
        open(PickerOpenRequest(app: app, file: file?.path, identity: identity, language: PickerWords.language,
                               reload: nil, resume: nil, site: site))
    }

    func reload() {
        guard let opening else { return }
        open(PickerOpenRequest(app: opening.app, file: file?.path, identity: opening.identity, language: opening.language,
                               reload: true, resume: true, site: opening.site))
    }

    func useSavedLibrary() {
        endPractice()
        file = nil
        failure = nil
        guard let opening else { return }
        catalog = nil
        state = nil
        open(PickerOpenRequest(app: opening.app, file: nil, identity: opening.identity, language: opening.language,
                               reload: nil, resume: true, site: opening.site))
    }

    func reportLibraryChoice(_ libraries: LibrarySources) { failure = .libraryChoice(libraries) }

    private func open(_ request: PickerOpenRequest) {
        libraryChooser = nil
        sourceRequest = nil
        opening = request
        openingTask?.cancel()
        let dismissal = dismissal
        isOpening = true
        // Text typed while the library opens is the person's and must survive the reply.
        editedDuringOpen = false
        openingTask = Task {
            do {
                // The next opening must follow the old window's last intents and dismissal.
                await dismissal?.value
                try Task.checkCancellation()
                pump?.cancel()
                pump = nil
                outbox.removeAll()
                sentDetails = [:]
                chosenKind = [:]
                let opened = try await openPicker(request)
                try Task.checkCancellation()
                let sources = opened.libraries.isEmpty && ReviewState.requested == nil
                    ? try? await engine.discoverZotero() : nil
                try Task.checkCancellation()
                discoveredZotero = sources?.zoteroPresence
                hasPreviousZotero = sources?.previousNightlyZotero != nil
                let selection = selectionSearch.take()
                let resumed = opened.state.resumed != nil
                // A draft or early keystroke can hide the original selection.
                if resumed || editedDuringOpen, selection != nil { copyPreservingSelection = true }
                refreshPasteDecision(updateNotice: false, pasteEnabled: opened.pasteEnabled)
                let openingTextPercent = hasTemporaryTextSize ? textPercent : (opened.largerText ? 150 : 100)
                let context = presentation(textPercent: openingTextPercent)
                let presented = try await engine.act(.presentation(presentation: context))
                try Task.checkCancellation()
                let typed = editedDuringOpen ? query : nil
                if typed != nil, selection != nil, !copyPreservingSelection {
                    copyPreservingSelection = true
                    refreshPasteDecision(updateNotice: false, pasteEnabled: opened.pasteEnabled)
                }
                catalog = opened
                appearance = opened.appearance
                density = opened.density
                searchGlyph = opened.searchGlyph
                if !hasTemporaryTextSize { textPercent = opened.largerText ? 150 : 100 }
                isOpening = false
                query = presented.query
                apply(presented)
                let updated = presentation(textPercent: openingTextPercent)
                if context.copy != updated.copy { send(.presentation(presentation: updated)) }
                shownPrompt = nil
                updateNoticeContext()
                if resumed { revealHighlight() }
                if let text = typed {
                    searchInput(text)
                } else if let selection, !resumed, libraryReady {
                    type(selection, selectionSeed: true)
                } else {
                    consumePendingReturn()
                }
            } catch {
                guard !Task.isCancelled else { return }
                isOpening = false
                pendingReturn = nil
                failure = .operation(error)
            }
        }
    }

    func dismiss(forDelivery: Bool = false) {
        announcer.cancel()
        openingGeneration &+= 1
        let wasOpen = opening != nil
        if libraryChooser != nil || sourceRequest != nil, !forDelivery { send(.cancelSource) }
        let wasPracticing = practicing
        endPractice()
        let discardSeed = selectionSeed
        selectionSeed = false
        selectionSearch = nil
        opening = nil
        openingTask?.cancel()
        if wasOpen {
            hiddenDraft = .unconfirmed
        }
        if wasOpen && !forDelivery {
            let previousDismissal = dismissal
            let openingTask = openingTask
            let pendingIntents = pump
            let shown = takeShownNotice()
            let hasQuery = !discardSeed && !query.isEmpty
            let composing = !wasPracticing && [searchField, locatorField].contains {
                ($0?.currentEditor() as? NSTextView)?.hasMarkedText() == true
            }
            pendingDismissals += 1
            dismissal = Task { [weak self, engine, acknowledgeNoticeShown] in
                await previousDismissal?.value
                await openingTask?.value
                await pendingIntents?.value
                if let shown { try? await acknowledgeNoticeShown(shown) }
                if discardSeed { _ = try? await engine.act(.type(query: "")) }
                let final = try? await engine.act(.dismiss)
                guard let self else { return }
                self.pendingDismissals -= 1
                guard let final else {
                    self.hiddenDraft = .unconfirmed
                    return
                }
                // A deliberate selection from Recents is also warm-only.
                let first = final.sections.lazy.compactMap { $0.rows.first?.id }.first
                let hasSelection = final.highlight != nil && final.highlight != first
                let inProgress = hasQuery || composing || !final.query.isEmpty || final.formatHeld
                    || hasSelection || final.citation.contains(where: \.added)
                let retention = TimeInterval(ibis_native_picker_draft_retention_seconds())
                self.hiddenDraft = inProgress ? .retained(until: self.now().addingTimeInterval(retention)) : .empty
            }
        }
        libraryChooser = nil
        sourceRequest = nil
        pendingReturn = nil
        sentDetails = [:]
        chosenKind = [:]
        isChangingFormat = false
        closeEditing(refocus: false)
        peek = nil
        showNumbers(false)
        resetResultsScroll()
        setOptionHeld(false)
        removalTask?.cancel()
        if !forDelivery {
            ibis_native_cancel()
            delivery = nil
            isDelivering = false
        }
    }

    func applySettings(_ settings: SettingsResult, resetTextSize: Bool) {
        appearance = settings.preferences.appearance
        density = settings.preferences.density
        searchGlyph = settings.preferences.searchGlyph
        if resetTextSize { hasTemporaryTextSize = false }
        if !hasTemporaryTextSize { textPercent = settings.preferences.largerText ? 150 : 100 }
    }

    private func presentation(textPercent: Int) -> PickerPresentation {
        PickerPresentation(copy: PickerPasteFeedback.noticeReason(pinnedDestination?.decision ?? pasteDecision),
                           hasPreviousZotero: hasPreviousZotero, noticeSurface: .delivery,
                           targetName: pinnedDestination?.name ?? targetName,
                           textPercent: UInt64(textPercent), zoteroPresence: discoveredZotero)
    }

    func changeSize(_ offset: Int) {
        hasTemporaryTextSize = true
        textPercent = min(200, max(100, textPercent + offset))
        send(.presentation(presentation: presentation(textPercent: textPercent)))
    }

    // MARK: Practice

    func startPractice() {
        guard screen?.empty?.kind == .practiceOffer else { return }
        beginPractice()
    }

    func startReviewPractice() {
        guard ReviewState.requested == .practice, screen?.empty?.kind == .choose else { return }
        beginPractice()
    }

    private func beginPractice() {
        guard let opening else { return }
        practicing = true
        query = ""
        state = nil
        selectionSeed = false
        pendingReturn = nil
        failure = nil
        isOpening = true
        let closing = dismissal
        openingTask = Task {
            do {
                await closing?.value
                try Task.checkCancellation()
                let reply = try await practiceEngine.practice(.open(language: opening.language))
                try Task.checkCancellation()
                isOpening = false
                practiceResult = reply
                apply(reply.state)
                if !query.isEmpty {
                    let submitted = pendingReturn
                    send(.type(query: query))
                    pendingReturn = submitted
                } else {
                    consumePendingReturn()
                }
            } catch {
                guard !Task.isCancelled else { return }
                endPractice()
                failure = .operation(error)
            }
        }
        focusSearch()
    }

    private func endPractice() {
        guard practicing else { return }
        let previous = dismissal
        let starting = openingTask
        let turns = pump
        starting?.cancel()
        turns?.cancel()
        pump = nil
        outbox.removeAll()
        pendingReturn = nil
        practicing = false
        practiceResult = nil
        query = ""
        state = catalog?.state
        isOpening = false
        dismissal = Task { [practiceEngine] in
            await previous?.value
            await starting?.value
            await turns?.value
            try? await practiceEngine.leavePractice()
        }
    }

    func choosePickerLibrary(locate: Bool = false) {
        guard !choosingLibrary else { return }
        guard practicing else {
            panel?.chooseLibrary(locate: locate)
            return
        }

        choosingLibrary = true
        endPractice()
        let generation = openingGeneration
        let closing = dismissal
        Task { [weak self] in
            await closing?.value
            guard let self else { return }
            choosingLibrary = false
            guard openingGeneration == generation else { return }
            panel?.chooseLibrary(locate: locate)
        }
    }

    private func completePractice() {
        guard practiceResult?.preview != nil, practiceResult?.completed == nil else { return }
        let submitted = query
        pump = Task {
            do {
                let reply = try await practiceEngine.practice(.complete)
                try Task.checkCancellation()
                if query == submitted {
                    practiceResult = reply
                    apply(reply.state)
                }
            } catch {
                guard !Task.isCancelled else { return }
                failure = .operation(error)
            }
            await drain()
        }
    }

    // MARK: Intents

    func searchInput(_ text: String) {
        guard searchNeedsLibrary, !text.isEmpty else {
            type(text)
            return
        }
        searchField?.currentEditor()?.string = query
        searchField?.stringValue = query
        choosePickerLibrary()
    }

    func type(_ text: String, selectionSeed: Bool = false) {
        guard text != query else { return }
        if isOpening { editedDuringOpen = true }
        if libraryChooser != nil || sourceRequest != nil { cancelLibraryChooser() }
        self.selectionSeed = selectionSeed
        query = text
        pendingReturn = nil
        failure = nil
        send(.type(query: text))
    }

    /// Intents go to the engine one at a time, in order. Typing coalesces:
    /// only the newest text waits behind the request in flight.
    func send(_ intent: PickerIntent) {
        guard opening != nil, !isOpening, !isDelivering else { return }
        guard practicing ? intent.practiceRequest != nil : libraryReady || intent.isNoticeFeedback else { return }
        // Passive notice changes carry no new search or delivery intent.
        if !intent.isNoticeFeedback { pendingReturn = nil }
        if case let .details(details, item) = intent { sentDetails[item] = details }
        if let last = outbox.last, intent.replaces(last) {
            outbox[outbox.count - 1] = intent
        } else {
            outbox.append(intent)
        }
        guard pump == nil else { return }
        pump = Task { [weak self] in await self?.drain() }
    }

    private func drain() async {
        while !outbox.isEmpty, !Task.isCancelled {
            let intent = outbox.removeFirst()
            do {
                let next: PickerState
                if practicing, let request = intent.practiceRequest {
                    let reply = try await practiceEngine.practice(request)
                    try Task.checkCancellation()
                    practiceResult = reply
                    next = reply.state
                } else {
                    next = try await engine.act(intent)
                }
                guard !Task.isCancelled else { return }
                // A reply to the newest details sent for a reference ends its wait.
                if case let .details(_, item) = intent, !outbox.contains(where: { $0.changesDetails(of: item) }) {
                    sentDetails[item] = nil
                }
                // An accepted action belongs to the click even if the picker has since hidden.
                if case let .noticeFeedback(.answered, _, prompt) = intent {
                    if prompt == .openAtLogin { loginOffer?.register() }
                    performNoticeOffer?(prompt)
                }
                if opening != nil, !isOpening {
                    apply(next, after: intent)
                    if case .remove = intent, next.notice?.kind == .removal { expireRemovalNotice() }
                    if case .toggle = intent, next.notice?.kind == .removal { expireRemovalNotice() }
                    if case .move = intent { revealHighlight() }
                }
            } catch {
                guard !Task.isCancelled else { return }
                guard opening != nil, !isOpening else { continue }
                if case .noticeFeedback = intent { continue }
                if case .selectSource = intent,
                   (error as? EngineClient.Rejected)?.data?.citationError == .changedItem,
                   let updated = try? await engine.act(.type(query: query)) {
                    guard !Task.isCancelled else { return }
                    guard opening != nil, !isOpening else { continue }
                    libraryChooser?.selected = nil
                    libraryChooser?.submitting = false
                    failure = nil
                    apply(updated)
                    continue
                }
                if error as? DaemonError == .changed, practicing {
                    endPractice()
                    failure = .operation(error)
                    return
                }
                failure = .operation(error)
                pendingReturn = nil
                if case .chooseSource = intent { sourceRequest = nil }
                if case .selectSource = intent { libraryChooser?.submitting = false }
                if case let .details(_, item) = intent { sentDetails[item] = nil }
                // The engine started a new session: show the citation it took back
                // rather than one it no longer holds.
                if error as? DaemonError == .changed, let opening {
                    open(PickerOpenRequest(app: opening.app, file: opening.file, identity: opening.identity,
                                           language: opening.language, reload: nil, resume: true, site: opening.site))
                    return
                }
            }
        }
        pump = nil
        consumeSourceRequest()
        consumePendingReturn()
    }

    /// An early Return delivers once, and only the query it was pressed on. It
    /// never delivers a row the person has not seen: the citation must be the
    /// engine's decided one or cite the highlight already on screen. Otherwise
    /// the settled results stay up for the person to choose.
    private func consumePendingReturn() {
        guard let pending = pendingReturn, settled else { return }
        pendingReturn = nil
        guard pending.query == query else { return }
        if state?.citationDecided == true || (pending.seen != nil && pending.seen == highlight) {
            deliver(copyOnly: pending.copyOnly, shown: pending.shown)
        }
    }

    private func apply(_ next: PickerState, after intent: PickerIntent? = nil) {
        let previous = state
        if showsList, next.sections.allSatisfy({ $0.rows.isEmpty }) {
            let layout = resultsLayout
            let height = layout.viewport.height > 0 ? layout.viewport.height : layout.preferredHeight
            previousResultsHeight = height / scale
        }
        state = next
        updateLibraryChooser(after: intent)
        if !showsList { resetResultsScroll() }
        if let editing, entry(editing) == nil { closeEditing(refocus: false) }
        // Peek follows the highlight, as Quick Look follows the selection.
        if peek != nil { peek = highlight.flatMap { item in rows.contains { $0.id == item } ? item : nil } }
        if let editing { examples(for: editing) }
        announcer.update(from: previous, to: next, after: intent) { [weak self] in $0.post(in: self) }
        panel?.fitHeight()
    }

    func move(_ step: Int) {
        send(.move(step: Int64(step)))
    }

    func highlight(_ item: ItemRef) {
        guard item != highlight else { return }
        send(.highlight(item: item))
    }

    /// Tab: what is typed and highlighted joins the citation; the field clears.
    func add() {
        guard !practicing, !rows.isEmpty, editing == nil else { return }
        query = ""
        send(.add)
        NSHapticFeedbackManager.defaultPerformer.perform(.alignment, performanceTime: .now)
        focusSearch()
    }

    func toggle(_ item: ItemRef) {
        let adding = !isAdded(item)
        send(.toggle(item: item))
        if adding { NSHapticFeedbackManager.defaultPerformer.perform(.alignment, performanceTime: .now) }
    }

    func remove(_ item: ItemRef) {
        send(.remove(item: item))
        focusSearch()
    }

    /// Ask the engine for its next notice when the removal message expires.
    private func expireRemovalNotice() {
        removalTask?.cancel()
        removalTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(4))
            guard !Task.isCancelled else { return }
            self?.updateNoticeContext()
        }
    }

    func setOptionHeld(_ held: Bool) {
        guard optionHeld != held else { return }
        optionHeld = held
    }

    func reorder(_ item: ItemRef, by step: Int) { send(.reorder(item: item, step: Int64(step))) }
    func undo() {
        removalTask?.cancel()
        send(.undo)
    }
    func keepOrder(_ on: Bool) { send(.keepOrder(on: on)) }

    /// A reference's details as the popover shows them: what was last sent
    /// while its reply is on the way, else what the engine holds.
    func details(for item: ItemRef) -> PickerDetails {
        sentDetails[item] ?? entry(item)?.details ?? .empty
    }

    /// The locator kind shown: one chosen on a blank value waits here until a value is typed.
    func locatorKind(for item: ItemRef) -> LocatorTerm {
        chosenKind[item] ?? details(for: item).locator?.term ?? .page
    }

    func changeDetails(_ item: ItemRef, to details: PickerDetails) {
        guard let entry = entry(item), details != self.details(for: item) else { return }
        // Changing a typed or highlighted reference adds it, and the engine clears the field.
        if !entry.added { query = "" }
        send(.details(details: details, item: item))
    }

    /// A new kind on a blank locator is kept until a value is typed; with a value it is sent.
    func chooseLocatorKind(_ item: ItemRef, _ term: LocatorTerm) {
        let current = details(for: item)
        guard let value = current.locator?.value, !value.isEmpty else {
            chosenKind[item] = term
            return
        }
        chosenKind[item] = nil
        changeDetails(item, to: current.with(locator: Locator(term: term, value: value)))
    }

    func changeLocator(_ item: ItemRef, value: String) {
        let term = locatorKind(for: item)
        if !value.isEmpty { chosenKind[item] = nil }
        changeDetails(item, to: details(for: item).with(locator: Locator(term: term, value: value)))
    }

    /// Delete in an empty field takes back the last added reference; ⌘Z returns it.
    func deleteInEmptyField() -> Bool {
        guard query.isEmpty, let last = added.last else { return false }
        remove(last.row.id)
        return true
    }

    /// Escape closes an open detail first, then returns to search or clears it.
    func escape(returningToSearch: Bool = false) -> Bool {
        if editing != nil { closeEditing(); return true }
        if peek != nil { peek = nil; return true }
        if libraryChooser != nil || sourceRequest != nil { cancelLibraryChooser(); return true }
        if returningToSearch, searchField != nil { focusSearch(); return true }
        guard !practicing, !query.isEmpty else { return false }
        query = ""
        send(.clearSearch)
        focusSearch()
        return true
    }

    func clearSearch() {
        query = ""
        send(.clearSearch)
        focusSearch()
    }

    func startOver() {
        guard resumed != nil else { return }
        query = ""
        failure = nil
        closeEditing(refocus: false)
        peek = nil
        send(.startOver)
        focusSearch()
    }

    /// An activation while the panel stays open cannot retarget this citation.
    func pasteTargetActivated(_ pid: Int32) {
        guard opening != nil, let targetPID, pid != targetPID, !pasteTargetChanged else { return }
        pasteTargetChanged = true
        refreshPasteDecision()
    }

    private func refreshPasteDecision(updateNotice: Bool = true, pasteEnabled: Bool? = nil) {
        guard let enabled = pasteEnabled ?? catalog?.pasteEnabled else { return }
        let previous = pasteDecision
        pasteDecision = pasteTargetChanged
            ? IbisTargetChanged
            : nativePasteDecision(targetPID ?? 0, enabled, copyPreservingSelection)
        if updateNotice, pasteDecision != previous {
            send(.presentation(presentation: presentation(textPercent: textPercent)))
        }
    }

    // MARK: Library choices

    func canChooseLibrary(for row: PickerRow) -> Bool {
        !practicing && !isOpening && !isDelivering && (row.searchRow?.candidates.count ?? 0) > 1
            && (!query.isEmpty || added.isEmpty || entry(row.id) != nil)
    }

    func chooseCitationLibrary(for row: PickerRow) {
        guard canChooseLibrary(for: row), sourceRequest == nil, libraryChooser == nil else { return }
        failure = nil
        pendingReturn = nil
        sourceRequest = .highlight(row.id)
        highlight(row.id)
        consumeSourceRequest()
    }

    private func consumeSourceRequest() {
        guard case let .highlight(row) = sourceRequest, settled else { return }
        sourceRequest = nil
        guard let index = citation.firstIndex(where: { $0.row.id == row }) else { return }
        let item = UInt64(index)
        if let choice = state?.preview?.alternative?.choices.first(where: { $0.item == item }) {
            showLibraryChooser(choice, delivery: nil)
        } else {
            sourceRequest = .choose(item)
            send(.chooseSource(item: item))
        }
    }

    private func showLibraryChooser(_ choice: LibraryChoice, delivery: PickerLibraryChooser.Delivery?) {
        closeEditing(refocus: false)
        peek = nil
        showNumbers(false)
        libraryChooser = PickerLibraryChooser(choice: choice, delivery: delivery)
    }

    func moveLibraryChoice(_ step: Int) { libraryChooser?.move(step) }

    func selectLibrary(_ record: String?) {
        guard let chooser = libraryChooser, !chooser.submitting,
              record.map(chooser.options.contains) ?? true else { return }
        libraryChooser?.selected = record
    }

    func confirmLibraryChoice() {
        guard let chooser = libraryChooser, !chooser.submitting, !isDelivering,
              let record = chooser.selected, chooser.options.contains(record) else { return }
        libraryChooser?.submitting = true
        failure = nil
        send(.selectSource(item: chooser.choice.item,
                           selection: RowSelection(recordId: record, revision: chooser.choice.revision)))
    }

    func cancelLibraryChooser() {
        sourceRequest = nil
        libraryChooser = nil
        send(.cancelSource)
        focusSearch()
    }

    func libraryConfirmationTitle(_ chooser: PickerLibraryChooser) -> String {
        guard let delivery = chooser.delivery else { return PickerWords.text(.useLibrary) }
        let decision = PickerPasteFeedback.decisionAtReturn(shown: delivery.shown, current: pasteDecision)
        if !delivery.copyOnly, decision == IbisPasted, let targetName {
            return PickerWords.text(.paste, targetName)
        }
        return PickerWords.text(.copyCitation)
    }

    private func updateLibraryChooser(after intent: PickerIntent?) {
        let choices = state?.preview?.alternative?.choices ?? []
        if case let .chooseSource(item) = intent, sourceRequest == .choose(item) {
            sourceRequest = nil
            if let choice = choices.first(where: { $0.item == item }) {
                showLibraryChooser(choice, delivery: nil)
            }
        } else if let chooser = libraryChooser {
            let replacement = choices.first { $0.item == chooser.choice.item && $0.rowId == chooser.choice.rowId }
            if case .selectSource = intent, chooser.submitting {
                if let next = replacement ?? (chooser.delivery == nil ? nil : choices.first) {
                    showLibraryChooser(next, delivery: chooser.delivery)
                } else {
                    libraryChooser = nil
                    focusSearch()
                    if let delivery = chooser.delivery {
                        pendingReturn = (delivery.copyOnly, query, delivery.shown, highlight)
                    }
                }
            } else if !chooser.submitting, let replacement, replacement != chooser.choice {
                showLibraryChooser(replacement, delivery: chooser.delivery)
            } else if !chooser.submitting, replacement == nil {
                libraryChooser = nil
                focusSearch()
            }
        }
    }

    // MARK: Delivery

    /// Return delivers what the footer shows, once the engine has caught up.
    /// ⌥Return copies it instead of pasting.
    func deliver(copyOnly: Bool = false) {
        deliver(copyOnly: copyOnly, shown: pasteDecision)
    }

    private func deliver(copyOnly: Bool, shown: IbisDelivery?) {
        guard opening != nil, !isDelivering else { return }
        if !settled {
            if pump == nil, !isOpening { send(.type(query: query)) }
            pendingReturn = (copyOnly, query, shown, state?.query == query && !isOpening ? highlight : nil)
            return
        }
        if practicing { completePractice(); return }
        if libraryChooser != nil { confirmLibraryChoice(); return }
        guard sourceRequest == nil else { return }
        if let choice = state?.preview?.alternative?.choices.first {
            showLibraryChooser(choice, delivery: .init(copyOnly: copyOnly, shown: shown))
            return
        }
        guard canRun(copyOnly ? .copy : .deliver), let preview = state?.preview else { return }
        let footer = pasteDecision
        refreshPasteDecision(updateNotice: false)
        let current = pasteDecision
        let decision = PickerPasteFeedback.decisionAtReturn(shown: shown, current: current)
        guard let writeCitation = beginCitationWrite() else { return }
        let attempt = UUID()
        delivery = attempt
        isDelivering = true
        // The engine pastes only on the first claim of this id, in any process.
        let request = PickerDeliverRequest(contentHash: preview.contentHash,
                                           delivery: attempt.uuidString.replacingOccurrences(of: "-", with: "").lowercased(),
                                           paste: !copyOnly && decision == IbisPasted && targetName != nil, ticket: preview.ticket)
        Task { [self] in
            do {
                let result = try await engine.deliver(request) { [weak self] grant in
                    guard let self, self.delivery == attempt, self.opening != nil,
                          self.state?.preview?.ticket == request.ticket else { return 0 }
                    let receipt = writeCitation(grant)
                    if receipt != 0 { self.panel?.dismiss(forDelivery: true) }
                    return receipt
                }
                guard delivery == attempt else { return }
                loginOffer?.recordCitationDelivery(result, copyOnly: copyOnly, shown: shown, decision: decision)
                switch result {
                case IbisPasted: didDeliver?()
                case nil:
                    failure = .copy
                    // The engine drops a preview whose write failed: fetch a new ticket for the next Return.
                    await refreshState(attempt)
                case let result?:
                    let reason = result == IbisCopied && !copyOnly && current != IbisPasted
                        ? current ?? result : result
                    didCopy?(PickerPasteFeedback.copied(reason))
                    // Only a paste that macOS refused asks for access. A Return under Copy copies and
                    // says so; the notice's Turn On Pasting… opens the guide.
                    if request.paste, reason == IbisNoPermission || reason == IbisAccessibilityRequired {
                        needsPasteAccess?()
                    } else {
                        didDeliver?()
                    }
                }
                if result != nil {
                    query = ""
                    hiddenDraft = .empty
                    acknowledgeShownNoticeAfterDelivery()
                }
            } catch {
                guard delivery == attempt else { return }
                if (error as? EngineClient.Rejected)?.data?.citationError == .changedItem,
                   let updated = try? await engine.act(.type(query: query)), delivery == attempt {
                    failure = nil
                    apply(updated)
                    if let choice = updated.preview?.alternative?.choices.first {
                        showLibraryChooser(choice, delivery: .init(copyOnly: copyOnly, shown: shown))
                    }
                } else if delivery == attempt {
                    failure = .operation(error)
                    await refreshState(attempt)
                }
            }
            if delivery == attempt {
                delivery = nil
                isDelivering = false
                // The picker is still open after a failed Return: its footer catches up with
                // the decision checked at Return, so the next Return does what it says.
                if pasteDecision != footer {
                    send(.presentation(presentation: presentation(textPercent: textPercent)))
                }
            }
        }
    }

    private static func beginNativeCitationWrite() -> ((PickerDeliverResult) -> UInt32)? {
        let token = ibis_native_begin()
        guard token != 0 else { return nil }
        return { grant in
            withUtf8(grant.text) { text in
                withUtf8(grant.html) { html in
                    withUtf8(grant.rtf) { rtf in
                        ibis_native_write(token, text, html, rtf, grant.paste, grant.giveBack)
                    }
                }
            }
        }
    }

    /// The session as the engine holds it now, read without changing it.
    private func refreshState(_ attempt: UUID) async {
        guard let opening, let saved = try? await engine.changeFormat(.readOnly, for: opening),
              delivery == attempt else { return }
        apply(saved)
    }

    // MARK: Formats

    func useFormatOnce(_ id: String?) {
        guard canRun(.format) else { return }
        send(.useFormat(id: id))
    }

    func rememberFormat(_ id: String) { changeFormat(remember: id, forget: nil) }
    func forgetFormat() { changeFormat(remember: nil, forget: true) }

    private func changeFormat(remember: String?, forget: Bool?) {
        guard canRun(.format), let opening, let scope = formatScope, scope.project == nil,
              scope.remembersFor != nil else { return }
        isChangingFormat = true
        let request = PickerChangeFormatRequest(expected: scope, forget: forget, remember: remember)
        Task {
            do {
                let next = try await engine.changeFormat(request, for: opening)
                isChangingFormat = false
                apply(next)
            } catch {
                isChangingFormat = false
                failure = .operation(error)
                if let saved = try? await engine.changeFormat(.readOnly, for: opening) { apply(saved) }
            }
        }
    }

    // MARK: Popover, Peek and focus

    func panelKeyChanged(_ key: Bool) {
        isKey = key
        if !key { announcer.cancel() }
    }

    func focusSearch() { searchField?.focus(caretAtEnd: true) }

    func restoreSearchFocus() {
        guard panel?.pickerIsOpen == true, panel?.isKeyWindow == true,
              editing == nil, libraryChooser == nil, !choosingLibrary, searchField?.hasFocus == false else { return }
        focusSearch()
    }

    func showNumbers(_ show: Bool) { if numbers != show { numbers = show } }

    private func resetResultsScroll() {
        if resultsOffset != 0 { resultsOffset = 0 }
        if revealRequest != nil { revealRequest = nil }
    }

    func updateResultsOffset(_ offset: CGFloat, byUser: Bool = false) {
        guard showsList else { return }
        if resultsOffset != offset { resultsOffset = offset }
        if revealRequest != nil, byUser || abs(navigationLayout.offset - offset) <= 0.5 { revealRequest = nil }
    }

    private func revealHighlight() {
        guard let highlight, let target = navigationLayout.revealOffset(for: highlight) else { return }
        revealRequest = target
    }

    func selectNumber(_ number: Int) -> Bool {
        // Wait for the scroll view to reach the requested offset before using its shortcuts.
        guard revealRequest == nil else { return false }
        let numbered = resultsLayout.numberedRows
        guard numbered.indices.contains(number - 1) else { return false }
        highlight(numbered[number - 1])
        return true
    }

    /// A click on the citation: one reference opens its details, several their menu.
    func citationClicked() {
        if citation.count > 1 { openCitationMenu() } else { edit() }
    }

    /// A library file dropped on the picker opens as the chooser would open it.
    func dropLibrary(_ file: URL) -> Bool {
        let extensions = (catalog?.libraryExtensions ?? []).map { $0.lowercased() }
        guard extensions.contains(file.pathExtension.lowercased()) else { return false }
        panel?.useLibrary(file)
        return true
    }

    /// ⌘L: the page and details of the reference Return would cite last.
    func edit(_ item: ItemRef? = nil) {
        guard let item = item ?? citation.last?.row.id else { return }
        if editing == item { closeEditing(); return }
        peek = nil
        editing = item
        formExamples = []
        examples(for: item)
        DispatchQueue.main.async { [weak self] in self?.locatorField?.focus(caretAtEnd: true) }
    }

    func closeEditing(refocus: Bool = true) {
        guard editing != nil else { return }
        editing = nil
        formsTask?.cancel()
        formExamples = []
        if refocus { focusSearch() }
    }

    func togglePeek(_ item: ItemRef? = nil) {
        guard !practicing, let item = item ?? highlight else { return }
        if item != highlight { highlight(item) }
        peek = peek == item ? nil : item
    }

    private func examples(for item: ItemRef) {
        formsTask?.cancel()
        guard let preview = state?.preview, !preview.ticket.isEmpty,
              let index = citation.firstIndex(where: { $0.row.id == item }) else { return }
        let request = PickerFormsRequest(contentHash: preview.contentHash, item: UInt64(index), ticket: preview.ticket)
        formsTask = Task {
            guard let reply = try? await engine.forms(request), !Task.isCancelled else { return }
            formExamples = reply.forms
        }
    }
}

private extension PickerIntent {
    var isNoticeFeedback: Bool {
        switch self {
        case .noticeContext, .noticeFeedback, .presentation: true
        default: false
        }
    }

    func changesDetails(of item: ItemRef) -> Bool {
        if case let .details(_, changed) = self { return changed == item }
        return false
    }

    /// Typing, and typing in one reference's details, keep only the newest text.
    func replaces(_ earlier: PickerIntent) -> Bool {
        switch (self, earlier) {
        case (.type, .type), (.noticeContext, .noticeContext), (.presentation, .presentation): true
        case let (.details(_, item), .details(_, previous)): item == previous
        default: false
        }
    }
}

extension PickerDetails {
    static let empty = PickerDetails(form: nil, locator: nil, prefix: nil, suffix: nil)
    func with(form: CitationForm?) -> Self { Self(form: form, locator: locator, prefix: prefix, suffix: suffix) }
    func with(locator: Locator?) -> Self { Self(form: form, locator: locator, prefix: prefix, suffix: suffix) }
    func with(prefix: String) -> Self { Self(form: form, locator: locator, prefix: prefix, suffix: suffix) }
    func with(suffix: String) -> Self { Self(form: form, locator: locator, prefix: prefix, suffix: suffix) }
}

func pickerError(_ error: Error) -> String {
    (error as? DaemonError)?.errorDescription
        ?? (error as? EngineClient.Rejected)?.zoteroDescription
        ?? PickerWords.text(.requestFailed)
}

/// Rust borrows this buffer only while body runs.
func withUtf8<T>(_ text: String?, _ body: (IbisUtf8) -> T) -> T {
    guard let text else { return body(IbisUtf8(data: nil, len: 0)) }
    return Array(text.utf8).withUnsafeBufferPointer { bytes in
        body(IbisUtf8(data: bytes.baseAddress, len: bytes.count))
    }
}

private extension Optional {
    /// The value, leaving nil behind.
    mutating func take() -> Wrapped? {
        defer { self = nil }
        return self
    }
}
