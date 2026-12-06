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
    @Published private(set) var query = "" {
        didSet { if query != oldValue { copiedScreenshot = false } }
    }
    @Published private(set) var practicing = false
    @Published private(set) var practiceResult: PickerPracticeResult?
    @Published private(set) var isOpening = false
    @Published private(set) var isDelivering = false
    @Published private(set) var isChangingFormat = false
    private enum Failure {
        case operation(Error)
        case libraryChoice(LibrarySources)
        case copy(String)
        case action
        case screenRecording(offersCopiedScreenshot: Bool)

        @MainActor var text: String? {
            switch self {
            case .operation(let error): pickerError(error)
            case .libraryChoice(let libraries): libraries.replacementProblem
            case let .copy(text): text
            case .action: PickerWords.text(.requestFailed)
            case .screenRecording: PickerWords.text(.screenRecordingRequired)
            }
        }
    }

    @Published private var failure: Failure?
    @Published private var copiedScreenshot = false
    @Published private var readingScreen = false
    private var screenSnip: ScreenSnip?
    private var screenSearch: Task<Void, Never>?
    private var screenTextFromClipboard = false
    private var shownPrompt: (UInt64, NoticePrompt)?
    private var availableNoticeOffers: [NoticePrompt] = []
    /// A staged update the next picker may offer to restart into.
    private var updateReady = false
    private var completedNoticeDeliveries: UInt64?
    var performNoticeOffer: ((NoticePrompt) -> Void)?
    /// The reference whose page and details are open in the popover.
    @Published private(set) var editing: ItemRef?
    @Published private(set) var explainingFormat: FormatExplanation?
    private var explanationTask: Task<Void, Never>?
    @Published private(set) var peek: ItemRef?
    @Published private(set) var renderedPeek: PickerPeek?
    private var previewPanel = false
    private var peekOverride: Bool?
    private var peekRequest: PickerPeekRequest?
    private var peekTask: Task<Void, Never>?
    @Published private(set) var numbers = false
    @Published private var resultsOffset: CGFloat = 0
    @Published private(set) var isKey = false
    /// While Option is held, Return copies; the delivery button says so.
    @Published private(set) var optionHeld = false
    @Published private(set) var pasteDecision: IbisDelivery?
    /// Requests a scroll when keyboard navigation or a resumed draft needs to reveal a row.
    @Published private(set) var revealRequest: CGFloat?
    @Published var appearance: Appearance = .system
    @Published var density: Density = .compact
    @Published var textSize: TextSize = .default
    @Published var pickerSize: PickerSize = .standard
    @Published var searchIcon: SearchIcon = .bird
    @Published var rowItemType = true
    @Published var doubleClickSends = true
    @Published var formatMenuOpen = false
    @Published var keyboardHelpOpen = false
    /// The size the engine last confirmed, and the newest size step still waiting for it.
    private var savedSize: TextSize = .default
    private var sizeStep = 0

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
    var didReceiveDelivery: ((String) -> Void)?
    /// Settings the picker saved itself, such as a text size from ⌘+.
    var didSaveSettings: ((SettingsResult) -> Void)?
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
    private lazy var practiceEngine = engine.separateConnection()
    private var discoveredZotero: ZoteroPresence?
    private var hasPreviousZotero = false
    private var highlightHidden = false
    private let nativePasteDecision: (Int32, Bool, Bool) -> IbisDelivery
    private(set) var openingGeneration: UInt64 = 0
    private var opening: PickerOpenRequest?
    private var openedOnlyForPractice = false
    private var openingTask: Task<Void, Never>?
    private(set) var dismissal: Task<Void, Never>?
    private var pendingDismissals = 0
    private var hiddenDraft = HiddenDraft.empty
    private var outbox: [PickerIntent] = []
    private var pump: Task<Void, Never>?
    private var highlighting: ItemRef?
    /// Return pressed before the engine caught up, bound to the query it was
    /// pressed on and the highlight on screen for that query, if any. It runs
    /// once, when that query settles; any new input drops it.
    private var pendingReturn: (copyOnly: Bool, query: String, shown: DeliveryPlan?, seen: ItemRef?, runAction: Bool)?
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

    var scale: CGFloat {
        switch textSize {
        case .smaller: 0.85
        case .default: 1
        case .larger: 1.5
        }
    }
    var sections: [PickerSection] { state?.screen.sections ?? [] }
    var inPalette: Bool { state?.palette != nil }
    var rows: [PickerRow] { sections.flatMap(\.rows) }
    var highlight: ItemRef? { state?.highlight }
    private var requestedHighlight: ItemRef? {
        for case let .highlight(item) in outbox.reversed() { return item }
        return highlighting ?? highlight
    }
    var peekRow: PickerRow? {
        guard let peek else { return nil }
        return rows.first { $0.id == peek } ?? (state?.palette != nil ? entry(peek)?.row : nil)
    }
    var highlightCard: PickerHighlight? { highlightHidden || isOpening ? nil : state?.zoteroHighlight }
    var waitsForHighlight: Bool { !highlightHidden && !isOpening && state?.zoteroHighlightPending == true }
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
        !optionHeld && screen?.deliveryPlan.action == .paste
    }

    var deliveryTitle: String {
        (optionHeld ? action(.copy)?.label : screen?.deliveryPlan.title) ?? ""
    }

    var deliveryShortTitle: String {
        (optionHeld ? screen?.copyShortTitle : screen?.deliveryPlan.shortTitle) ?? ""
    }

    var deliveryKey: String? { key(for: optionHeld ? .copy : .deliver)?.glyph }

    /// The captured application's icon is a native effect.
    var destinationIcon: NSImage? {
        guard showsPaste else { return nil }
        if let pinnedDestination { return pinnedDestination.icon }
        guard let targetPID, let app = NSRunningApplication(processIdentifier: targetPID) else { return nil }
        return app.icon
    }

    var showsList: Bool { !rows.isEmpty }
    var showsFooter: Bool { screen?.showActionRow == true }
    var citationWarnings: String? {
        guard showsFooter, !practicing, !inPalette, let warnings = state?.screen.preview?.warnings, !warnings.isEmpty else { return nil }
        return warnings.map(\.text).joined(separator: "\n")
    }

    /// Native failures that cannot be included in an engine reply.
    var clientProblem: String? { failure?.text }
    func reportFailedAction() { failure = .action }
    func dismissClientProblem() { failure = nil }
    var screenRecordingFixes: [PickerFix] {
        guard case .screenRecording(let offersCopiedScreenshot)? = failure else { return [] }
        return offersCopiedScreenshot ? [.allowScreenRecording, .useCopiedScreenshot] : [.allowScreenRecording]
    }
    var readsAs: String? {
        if readingScreen { return PickerWords.text(.readingScreenText) }
        return copiedScreenshot ? PickerWords.text(.copiedScreenshot) : state?.readsAs
    }
    var isSearchingScreen: Bool { screenSearch != nil }
    var isCapturingScreen: Bool { screenSnip != nil }

    var engineNotice: PickerNotice? {
        screen?.notice
    }

    var hasNotice: Bool { engineNotice != nil || clientProblem != nil }

    func noticeShown(_ notice: PickerNotice) {
        guard let prompt = notice.prompt,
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
            if let status = notice.status { runFix(status.fix, item: status.item) }
        case .undo: undo()
        case .respond:
            if let prompt = notice.prompt {
                send(.noticeFeedback(feedback: .answered, opening: notice.opening, prompt: prompt))
            }
        case nil: if notice.command == .startOver { startOver() }
        }
    }

    func dismissNotice(_ notice: PickerNotice) {
        if notice.kind == .onlineResult {
            send(.dismissOnlineResult)
            restoreSearchFocus()
            return
        }
        guard let prompt = notice.prompt else { return }
        send(.noticeFeedback(feedback: .dismissed, opening: notice.opening, prompt: prompt))
        restoreSearchFocus()
    }

    func offerNotices(_ offers: [NoticePrompt], completedDeliveries: UInt64) {
        availableNoticeOffers = offers
        completedNoticeDeliveries = completedDeliveries
        updateNoticeContext()
    }

    /// An update is staged, or no longer is: the engine may offer Restart to Update once.
    func offerUpdate(_ ready: Bool) {
        guard ready != updateReady else { return }
        updateReady = ready
        updateNoticeContext()
    }

    func updateNoticeContext() {
        guard opening != nil, libraryReady, !isOpening, !practicing else { return }
        let deliveries = completedNoticeDeliveries ?? loginOffer?.completedDeliveries ?? 0
        let offers = updateReady && !availableNoticeOffers.contains(.restartToUpdate)
            ? [.restartToUpdate] + availableNoticeOffers : availableNoticeOffers
        send(.noticeContext(completedDeliveries: deliveries, offers: offers))
    }

    var searchVisible: Bool { screen?.searchPrompt != nil || isOpening && screen == nil }
    var showsSearchOptions: Bool {
        screen.map { !$0.filters.isEmpty || ($0.chosenLabel != nil && !query.isEmpty) } ?? false
    }
    var searchHint: String? { readsAs ?? screen?.emptySearchHint }

    private func upperBands(_ grid: PickerGrid) -> CGFloat {
        (searchVisible ? grid.header : 0) + (showsSearchOptions ? grid.status : 0)
            + (searchHint == nil ? 0 : grid.hint)
            + (highlightCard == nil ? 0 : grid.highlightCard)
            + (engineNotice?.placement == .banner ? grid.banner : 0)
    }

    private func lowerBands(_ grid: PickerGrid) -> CGFloat {
        (showsFooter || practicing ? 1 + grid.footer : 0)
            + (screen?.preview != nil ? 1 + grid.preview : 0)
            + (engineNotice?.placement == .preview && screen?.preview == nil ? grid.status : 0)
    }

    func openingHeight(_ grid: PickerGrid, available: CGSize) -> CGFloat {
        let height = screen?.expanded == true ? LayoutTokens.pickerResultsHeight : LayoutTokens.pickerEmptyHeight
        return min(CGFloat(height) * grid.s, available.height)
    }

    func emptyViewport(in size: CGSize, grid: PickerGrid) -> CGFloat {
        max(0, size.height - upperBands(grid) - 1 - lowerBands(grid))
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
        open(PickerOpenRequest(app: app, editor: nil, file: file?.path, identity: identity, language: PickerWords.language,
                               presentation: initialPresentation(),
                               reload: nil, resume: true, site: site, summoned: true))
    }

    var editorRequest: UInt64? { opening?.editor }

    func presentForEditor(_ request: UInt64) {
        dismiss()
        copyPreservingSelection = false
        query = ""
        catalog = nil
        state = nil
        failure = nil
        targetName = nil
        targetPID = nil
        pasteTargetChanged = false
        pasteDecision = nil
        open(PickerOpenRequest(app: nil, editor: request, file: file?.path, identity: nil,
                               language: PickerWords.language, presentation: nil,
                               reload: nil, resume: false, site: nil, summoned: true))
    }

    func reload() {
        guard let opening else { return }
        open(PickerOpenRequest(app: opening.app, editor: opening.editor, file: file?.path,
                               identity: opening.identity, language: opening.language,
                               presentation: opening.editor == nil ? initialPresentation() : nil,
                               reload: true, resume: true, site: opening.site, summoned: false))
    }

    func useSavedLibrary() {
        endPractice()
        file = nil
        failure = nil
        guard let opening else { return }
        catalog = nil
        state = nil
        open(PickerOpenRequest(app: opening.app, editor: opening.editor, file: nil,
                               identity: opening.identity, language: opening.language,
                               presentation: opening.editor == nil ? initialPresentation() : nil,
                               reload: nil, resume: true, site: opening.site, summoned: false))
    }

    func reportLibraryChoice(_ libraries: LibrarySources) { failure = .libraryChoice(libraries) }

    private func open(_ request: PickerOpenRequest) {
        closeWhyFormat(refocus: false)
        setPeek(nil)
        opening = request
        openedOnlyForPractice = false
        openingTask?.cancel()
        let dismissal = dismissal
        isOpening = true
        // Text typed while the library opens is the person's and must survive the reply.
        editedDuringOpen = false
        highlightHidden = false
        openingTask = Task {
            do {
                // The next opening must follow the old window's last intents and dismissal.
                await dismissal?.value
                // Dismissal follows the editor's opening even if it has already hidden.
                if request.editor == nil { try Task.checkCancellation() }
                pump?.cancel()
                pump = nil
                outbox.removeAll()
                highlighting = nil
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
                let context = presentation()
                let presented = try await engine.act(.presentation(presentation: context))
                try Task.checkCancellation()
                let typed = editedDuringOpen ? query : nil
                if typed != nil, selection != nil, !copyPreservingSelection {
                    copyPreservingSelection = true
                    refreshPasteDecision(updateNotice: false, pasteEnabled: opened.pasteEnabled)
                }
                pickerSize = opened.pickerSize
                rowItemType = opened.rowItemType
                searchIcon = opened.searchIcon
                doubleClickSends = opened.doubleClickSends
                catalog = opened
                appearance = opened.appearance
                density = opened.density
                textSize = opened.textSize
                savedSize = opened.textSize
                previewPanel = opened.previewPanel
                isOpening = false
                query = presented.query
                apply(presented)
                let updated = presentation()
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
        cancelScreenSearch(dismissing: panel)
        copiedScreenshot = false
        openingGeneration &+= 1
        let wasOpen = opening != nil && !openedOnlyForPractice
        let wasEditor = editorRequest != nil
        let wasPracticing = practicing
        endPractice()
        let discardSeed = selectionSeed
        selectionSeed = false
        selectionSearch = nil
        opening = nil
        openedOnlyForPractice = false
        highlightHidden = true
        if state?.zoteroHighlight != nil { state = catalog?.state }
        openingTask?.cancel()
        if wasOpen { hiddenDraft = wasEditor ? .empty : .unconfirmed }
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
                if wasEditor { return }
                guard let final else {
                    self.hiddenDraft = .unconfirmed
                    return
                }
                // A deliberate selection from Recents is also warm-only.
                let first = final.screen.sections.lazy.compactMap { $0.rows.first?.id }.first
                let hasSelection = final.highlight != nil && final.highlight != first
                let inProgress = hasQuery || composing || !final.query.isEmpty || final.formatHeld
                    || hasSelection || final.citation.contains(where: \.added)
                let retention = TimeInterval(ibis_native_picker_draft_retention_seconds())
                self.hiddenDraft = inProgress ? .retained(until: self.now().addingTimeInterval(retention)) : .empty
            }
        }
        pendingReturn = nil
        sentDetails = [:]
        chosenKind = [:]
        isChangingFormat = false
        closeEditing(refocus: false)
        closeWhyFormat(refocus: false)
        peekOverride = nil
        setPeek(nil)
        showNumbers(false)
        resetResultsScroll()
        setOptionHeld(false)
        removalTask?.cancel()
        formatMenuOpen = false
        keyboardHelpOpen = false
        if !forDelivery {
            ibis_native_cancel()
            delivery = nil
            isDelivering = false
        }
    }

    func applySettings(_ settings: SettingsResult) {
        pickerSize = settings.preferences.pickerSize
        rowItemType = settings.preferences.rowItemType
        searchIcon = settings.preferences.searchIcon
        doubleClickSends = settings.preferences.doubleClickSends
        appearance = settings.preferences.appearance
        density = settings.preferences.density
        textSize = settings.preferences.textSize
        savedSize = settings.preferences.textSize
        if previewPanel != settings.preferences.previewPanel {
            previewPanel = settings.preferences.previewPanel
            peekOverride = nil
            refreshPeek()
        }
    }

    private func presentation() -> PickerPresentation {
        let proof = pinnedDestination?.decision ?? pasteDecision
        return PickerPresentation(copy: proof?.copyReason, hasPreviousZotero: hasPreviousZotero,
                                  pasteReady: proof == IbisPasted,
                                  targetName: pinnedDestination?.name ?? targetName,
                                  zoteroPresence: discoveredZotero)
    }

    private func initialPresentation() -> PickerPresentation {
        // The engine applies saved consent to the native capability.
        refreshPasteDecision(updateNotice: false, pasteEnabled: true)
        return presentation()
    }

    /// Saves the next size in the order Settings lists them; the engine's
    /// reply redraws the picker and its actions.
    func changeSize(_ step: Int) {
        let sizes = SettingsDeclaration.textSizes
        guard let here = sizes.firstIndex(of: textSize) else { return }
        saveSize(sizes[min(max(here + step, 0), sizes.count - 1)])
    }

    func resetSize() { saveSize(.default) }

    private func saveSize(_ size: TextSize) {
        guard size != textSize else { return }
        sizeStep += 1
        let step = sizeStep
        textSize = size
        Task { [engine] in
            _ = try? await engine.setPreference(.textSize, .string(size.rawValue))
            // Read back what the file holds: a refused write or a reset meanwhile wins over this step,
            // and only the newest step redraws.
            let saved = try? await engine.readSettings()
            guard step == sizeStep else { return }
            guard let saved else {
                textSize = savedSize
                return
            }
            applySettings(saved)
            didSaveSettings?(saved)
            send(.presentation(presentation: presentation()))
        }
    }

    // MARK: Practice

    func startPractice() {
        guard screen?.empty?.kind == .practiceOffer else { return }
        beginPractice()
    }

    func presentPractice() {
        dismiss()
        catalog = nil
        copyPreservingSelection = false
        targetName = nil
        targetPID = nil
        pasteTargetChanged = false
        pasteDecision = nil
        opening = PickerOpenRequest(app: nil, editor: nil, file: nil, identity: nil, language: PickerWords.language,
                                    presentation: nil, reload: nil, resume: false, site: nil, summoned: nil)
        openedOnlyForPractice = true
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
                let reply = try await practiceEngine.openPractice(opening.language)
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

    func searchInput(_ text: String) { type(text) }

    func type(_ text: String, selectionSeed: Bool = false) {
        guard text != query else { return }
        if readingScreen { cancelScreenSearch() }
        if isOpening { editedDuringOpen = true }
        highlightHidden = true
        self.selectionSeed = selectionSeed
        query = text
        pendingReturn = nil
        failure = nil
        send(.type(query: text))
    }

    func searchFromScreen() {
        guard !isSearchingScreen, panel?.pickerIsOpen == true else { return }
        if ScreenSnip.canCapture {
            startScreenSearch(copied: false)
        } else {
            showScreenRecordingChoices()
            ScreenSnip.requestAccessOnce()
        }
    }

    func useCopiedScreenshot() {
        guard screenRecordingFixes.contains(.useCopiedScreenshot), canRun(.searchFromScreen) else { return }
        startScreenSearch(copied: true)
    }

    private func showScreenRecordingChoices() {
        failure = .screenRecording(offersCopiedScreenshot: ScreenText.hasCopiedImage)
    }

    private func startScreenSearch(copied: Bool) {
        guard !isSearchingScreen, let panel, panel.pickerIsOpen else { return }
        pendingReturn = nil
        closeEditing(refocus: false)
        let snip = copied ? nil : ScreenSnip()
        screenSnip = snip
        readingScreen = copied
        failure = nil
        screenSearch = Task { [weak self] in
            guard let self, !Task.isCancelled else { return }
            defer {
                if !Task.isCancelled {
                    screenSearch = nil
                    readingScreen = false
                }
            }
            do {
                let lines: [String]
                if let snip {
                    panel.prepareForScreenCapture()
                    let image: CGImage?
                    do {
                        defer {
                            if !Task.isCancelled {
                                screenSnip = nil
                                panel.fitHeight()
                                panel.focusSearch()
                            }
                        }
                        image = try await snip.capture()
                        try Task.checkCancellation()
                        readingScreen = image != nil
                    }
                    guard let image else { return }
                    lines = try await ScreenText.read(image)
                } else {
                    panel.focusSearch()
                    guard let recognized = try await ScreenText.readCopiedImage() else {
                        if !Task.isCancelled { showScreenRecordingChoices() }
                        return
                    }
                    lines = recognized
                }
                try Task.checkCancellation()
                readingScreen = false
                screenTextFromClipboard = copied
                send(.screenText(lines: lines))
                await pump?.value
            } catch {
                if !Task.isCancelled { failure = .operation(error) }
            }
        }
    }

    private func cancelScreenSearch(dismissing picker: PickerPanel? = nil) {
        guard let screenSearch else { return }
        screenSearch.cancel()
        self.screenSearch = nil
        screenSnip?.cancel(dismissing: picker)
        screenSnip = nil
        readingScreen = false
    }

    func pollHighlight() {
        if waitsForHighlight && settled {
            send(.presentation(presentation: presentation()))
        }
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
        var paletteEffect: (effect: PickerPaletteEffect, query: String, highlight: ItemRef?)?
        while !outbox.isEmpty, !Task.isCancelled {
            let intent = outbox.removeFirst()
            if case let .highlight(item) = intent { highlighting = item }
            defer { if !Task.isCancelled { highlighting = nil } }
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
                    let currentQuery = state?.query == query
                    apply(next, after: intent)
                    if case .runPalette = intent, currentQuery, let effect = next.paletteEffect {
                        paletteEffect = (effect, next.query, next.highlight)
                    }
                    if next.screen.notice?.kind == .removal {
                        switch intent {
                        case .remove, .toggle, .redo, .runPalette: expireRemovalNotice()
                        default: break
                        }
                    }
                    if case .move = intent { revealHighlight() }
                }
            } catch {
                guard !Task.isCancelled else { return }
                guard opening != nil, !isOpening else { continue }
                if case .noticeFeedback = intent { continue }
                if error as? DaemonError == .changed, practicing {
                    endPractice()
                    failure = .operation(error)
                    return
                }
                failure = .operation(error)
                pendingReturn = nil
                // An add waiting behind a refused search or move would take the wrong row.
                outbox.removeAll { if case .add = $0 { true } else { false } }
                if case let .details(_, item) = intent { sentDetails[item] = nil }
                // The engine started a new session: show the citation it took back
                // rather than one it no longer holds.
                if error as? DaemonError == .changed, let opening {
                    if let editor = opening.editor {
                        panel?.editorRequestEnded(editor)
                        return
                    }
                    open(PickerOpenRequest(app: opening.app, editor: nil, file: opening.file, identity: opening.identity,
                                           language: opening.language, presentation: initialPresentation(),
                                           reload: nil, resume: true, site: opening.site, summoned: false))
                    return
                }
            }
        }
        pump = nil
        refreshPeek()
        if let paletteEffect, settled, query == paletteEffect.query, highlight == paletteEffect.highlight {
            performPaletteEffect(paletteEffect.effect)
        }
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
        if pending.runAction {
            if screen?.enterAction == .runPalette { _ = runPalette(); return }
            if resolveLibraryIfNeeded() { return }
        }
        if state?.citationDecided == true || (pending.seen != nil && pending.seen == highlight) {
            deliver(copyOnly: pending.copyOnly, shown: pending.shown)
        }
    }

    private func apply(_ next: PickerState, after intent: PickerIntent? = nil) {
        let previous = state
        if case .screenText? = intent, query == previous?.query,
           !next.status.contains(where: { $0.cause == .noScreenText }) {
            selectionSeed = false
            query = next.query
            copiedScreenshot = screenTextFromClipboard
        }
        if query == previous?.query, next.query != query {
            switch intent {
            case .openPalette?, .closePalette?, .clearSearch?, .removeFilter?, .runPalette?:
                selectionSeed = false
                query = next.query
            default: break
            }
        }
        state = next
        if !showsList || (previous?.palette != nil) != inPalette { resetResultsScroll() }
        if let editing, entry(editing) == nil { closeEditing(refocus: false) }
        if previous?.format != next.format || previous?.formatScope != next.formatScope {
            renderedPeek = nil
        }
        if previous?.citation != next.citation || previous?.formatScope != next.formatScope || previous?.format != next.format {
            closeWhyFormat(refocus: false)
        }
        refreshPeek()
        if let editing { examples(for: editing) }
        announcer.update(from: previous, to: next, after: intent) { [weak self] in $0.post(in: self) }
    }

    func move(_ step: Int) {
        send(.move(step: Int64(step)))
    }

    func highlight(_ item: ItemRef) {
        guard item != requestedHighlight else { return }
        send(.highlight(item: item))
    }

    /// ⇧↩ in search: what is typed and highlighted joins the citation; the field clears.
    func add() {
        guard !isSearchingScreen, !practicing, !rows.isEmpty, editing == nil,
              !inPalette else { return }
        if settled, let highlight, isAdded(highlight) {
            remove(highlight)
            return
        }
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

    func reportInput(_ action: PickerCommand?, mouse: Bool) {
        send(.inputUsed(action: action, mouse: mouse))
    }

    func reportButton(_ action: PickerCommand) {
        if let type = NSApp.currentEvent?.type, type == .leftMouseUp || type == .leftMouseDown {
            reportInput(action, mouse: true)
        }
    }

    func remove(_ item: ItemRef) {
        send(.remove(item: item))
        focusSearch()
    }

    /// Ask the engine for its next notice when the removal message expires.
    private func expireRemovalNotice() {
        removalTask?.cancel()
        removalTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(8))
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
    func redo() {
        removalTask?.cancel()
        send(.redo)
    }

    func previewFormat(_ request: PickerFormatPreviewRequest) async throws -> PickerFormatPreviewResult {
        try await engine.previewFormat(request)
    }

    func formatMenu(_ request: PickerFormatMenuRequest) async throws -> PickerFormatMenu {
        try await engine.formatMenu(request)
    }

    func copyBibliography() {
        guard settled, screen?.preview?.entry != nil else { return }
        deliver(copyOnly: true, shown: screen?.deliveryPlan, bibliography: true)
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
        if readingScreen { cancelScreenSearch(); return true }
        if keyboardHelpOpen { keyboardHelpOpen = false; focusSearch(); return true }
        if formatMenuOpen { closeFormatMenu(); return true }
        if editing != nil { closeEditing(); return true }
        if explainingFormat != nil { closeWhyFormat(); return true }
        if peek != nil { peekOverride = false; setPeek(nil); return true }
        if inPalette { send(.closePalette); focusSearch(); return true }
        if returningToSearch, searchField != nil { focusSearch(); return true }
        guard !practicing, !query.isEmpty else { return false }
        query = ""
        send(.clearSearch)
        focusSearch()
        return true
    }

    func clearSearch() {
        if !inPalette { query = "" }
        send(.clearSearch)
        focusSearch()
    }

    func startOver() {
        guard canRun(.startOver) else { return }
        query = ""
        failure = nil
        closeEditing(refocus: false)
        closeWhyFormat(refocus: false)
        setPeek(nil)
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
            send(.presentation(presentation: presentation()))
        }
    }

    // MARK: Delivery

    /// Return delivers what the footer shows, once the engine has caught up.
    /// ⌥Return copies it instead of pasting.
    func deliver(copyOnly: Bool = false, runAction: Bool = false) {
        deliver(copyOnly: copyOnly || optionHeld, shown: screen?.deliveryPlan, runAction: runAction)
    }

    private func deliver(copyOnly: Bool, shown: DeliveryPlan?, runAction: Bool = false, bibliography: Bool = false) {
        guard opening != nil, !isDelivering, !isSearchingScreen else { return }
        if !settled {
            if pump == nil, !isOpening { send(.type(query: query)) }
            pendingReturn = (copyOnly, query, shown, state?.query == query && !isOpening ? highlight : nil, runAction)
            return
        }
        if runAction {
            switch screen?.enterAction {
            case .runPalette: _ = runPalette(); return
            case .recovery: _ = resolveLibraryIfNeeded(); return
            case .deliver: break
            case nil: return
            }
        }
        if practicing { completePractice(); return }
        guard canRun(copyOnly ? .copy : .deliver), let preview = state?.screen.preview else { return }
        let toEditor = editorRequest != nil
        let footer = pasteDecision
        if !toEditor { refreshPasteDecision(updateNotice: false) }
        let intent: DeliveryIntent = bibliography ? .copyBibliography : copyOnly ? .copy : .return(
            refusal: pasteDecision?.copyReason, shown: shown?.action ?? .copy, shownReason: shown?.reason
        )
        let writeCitation = toEditor ? nil : beginCitationWrite()
        guard toEditor || writeCitation != nil else { return }
        let attempt = UUID()
        delivery = attempt
        isDelivering = true
        // The engine pastes only on the first claim of this id, in any process.
        let request = PickerDeliverRequest(contentHash: preview.contentHash,
                                           delivery: attempt.uuidString.replacingOccurrences(of: "-", with: "").lowercased(),
                                           intent: intent, ticket: preview.ticket)
        Task { [self] in
            do {
                let result = try await engine.deliver(request, write: { [weak self] grant in
                    guard let self, self.delivery == attempt, self.opening != nil,
                          self.state?.screen.preview?.ticket == request.ticket else { return 0 }
                    if let editor = grant.editor {
                        let copied = editor.copy ? self.beginCitationWrite()?(grant) ?? 0 : 0
                        return grant.plan.action == .sendToEditor ? 1 : copied
                    }
                    // Word may take it as a live citation: the clipboard waits.
                    let receipt = grant.plan.action == .paste && grant.word != nil ? WordPane.held : writeCitation?(grant) ?? 0
                    if receipt != 0 { self.panel?.dismiss(forDelivery: true) }
                    return receipt
                }, paste: { [weak self] grant in
                    // A fresh write, since the held one's time to paste has run.
                    self?.beginCitationWrite()?(grant) ?? 0
                })
                guard delivery == attempt else { return }
                guard let result else {
                    panel?.dismiss(forDelivery: true)
                    query = ""
                    hiddenDraft = .empty
                    didDeliver?()
                    delivery = nil
                    isDelivering = false
                    return
                }
                loginOffer?.recordCitationDelivery(result)
                if case .writeFailed = result.effect {
                    failure = .copy(result.text)
                    // The engine drops a preview whose write failed: fetch a new ticket for the next Return.
                    await refreshState(attempt)
                } else {
                    didReceiveDelivery?(result.text)
                    if result.fix == .allowPaste {
                        needsPasteAccess?()
                    } else {
                        didDeliver?()
                    }
                    query = ""
                    hiddenDraft = .empty
                    acknowledgeShownNoticeAfterDelivery()
                }
            } catch {
                guard delivery == attempt else { return }
                failure = .operation(error)
                await refreshState(attempt)
            }
            if delivery == attempt {
                delivery = nil
                isDelivering = false
                // The picker is still open after a failed Return: its footer catches up with
                // the decision checked at Return, so the next Return does what it says.
                if pasteDecision != footer {
                    send(.presentation(presentation: presentation()))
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
                        ibis_native_write(token, text, html, rtf, grant.plan.action == .paste, grant.giveBack)
                    }
                }
            }
        }
    }

    /// The session as the engine holds it now, read without changing it.
    private func refreshState(_ attempt: UUID) async {
        guard let opening, let saved = try? await engine.readFormat(for: opening),
              delivery == attempt else { return }
        apply(saved)
    }

    // MARK: Formats

    func useFormatOnce(_ id: String?) {
        guard canRun(.format) else { return }
        send(.useFormat(id: id))
    }

    func rememberFormat(_ id: String) {
        guard let scope = formatScope, scope.remembersFor != nil else { return }
        changeFormat(.remember(expected: scope, format: id))
    }

    func forgetFormat() {
        guard let scope = formatScope, scope.remembersFor != nil else { return }
        changeFormat(.forget(expected: scope))
    }

    func changeFormat(_ request: PickerChangeFormatRequest) {
        guard canRun(.format), let opening else { return }
        if formatScope?.project != nil {
            guard case .pin = request else { return }
        }
        isChangingFormat = true
        let generation = openingGeneration
        Task {
            do {
                let next = try await engine.changeFormat(request, for: opening)
                guard openingGeneration == generation else { return }
                isChangingFormat = false
                apply(next)
            } catch {
                guard openingGeneration == generation else { return }
                isChangingFormat = false
                failure = .operation(error)
                if let saved = try? await engine.readFormat(for: opening), openingGeneration == generation { apply(saved) }
            }
        }
    }

    func openWhyFormat() {
        guard canRun(.whyFormat), let state else { return }
        closeEditing(refocus: false)
        closeWhyFormat(refocus: false)
        explainingFormat = .loading
        let request = PickerWhyFormatRequest(revision: state.revision)
        explanationTask = Task { [weak self, engine] in
            do {
                let reply = try await engine.whyFormat(request)
                guard !Task.isCancelled else { return }
                self?.explainingFormat = .ready(reply)
            } catch {
                guard !Task.isCancelled else { return }
                self?.explainingFormat = .unavailable(pickerError(error))
            }
        }
    }

    func closeWhyFormat(refocus: Bool = true) {
        guard explainingFormat != nil else { return }
        explanationTask?.cancel()
        explainingFormat = nil
        if refocus { returnFromPopover() }
    }

    // MARK: Popover, Peek and focus

    func panelKeyChanged(_ key: Bool) {
        isKey = key
        if !key { announcer.cancel() }
    }

    func focusSearch() { searchField?.focus(caretAtEnd: true) }

    func restoreSearchFocus() {
        guard panel?.pickerIsOpen == true, panel?.isKeyWindow == true,
              editing == nil, !choosingLibrary, searchField?.hasFocus == false else { return }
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
        guard !inPalette, revealRequest == nil else { return false }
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
        closeWhyFormat(refocus: false)
        setPeek(nil)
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
        refreshPeek()
        if refocus { focusSearch() }
    }

    func togglePeek(_ item: ItemRef? = nil) {
        let reference = state?.palette == nil ? requestedHighlight : citation.last?.row.id
        guard !practicing, let item = item ?? reference else { return }
        if state?.palette == nil, item != reference {
            peekOverride = true
            highlight(item)
        } else {
            peekOverride = !(peekOverride ?? previewPanel)
        }
        refreshPeek()
    }

    private func setPeek(_ item: ItemRef?) {
        if peek != item {
            peek = item
            renderedPeek = nil
            peekTask?.cancel()
            peekRequest = nil
        }
    }

    private func refreshPeek() {
        guard opening != nil, !practicing, !isOpening, editing == nil, peekOverride ?? previewPanel else {
            setPeek(nil)
            return
        }
        let selected = state?.palette == nil ? requestedHighlight : citation.last?.row.id
        setPeek(selected)
        guard settled, let item = peekRow?.id, let revision = state?.revision else { return }
        let request = PickerPeekRequest(item: item, revision: revision)
        guard request != peekRequest else { return }
        peekTask?.cancel()
        peekRequest = request
        peekTask = Task { [weak self, engine] in
            while !Task.isCancelled {
                let preview = try? await engine.peek(request)
                guard !Task.isCancelled, let self, settled, peekRequest == request,
                      state?.revision == request.revision else { return }
                if preview?.pending != true {
                    renderedPeek = preview
                    return
                }
                try? await Task.sleep(for: .milliseconds(35))
            }
        }
    }

    private func examples(for item: ItemRef) {
        formsTask?.cancel()
        guard let preview = state?.screen.preview, !preview.ticket.isEmpty,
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
        case .noticeContext, .noticeFeedback, .presentation, .inputUsed: true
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
        ?? (error as? EngineClient.Rejected)?.data.text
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
