import AppKit
import CIbisNative
import Combine
import SwiftUI
import UniformTypeIdentifiers

/// The picker's one store. The engine's session owns the citation: the
/// results, the highlighted row, the references added and what Return
/// delivers arrive in `state` (decision 0066). The store keeps only what is
/// the shell's own: the field's text, the window, Peek, the details popover,
/// focus and the keys.
@MainActor
final class PickerStore: ObservableObject {
    /// Where controls sit, so menus open at them; the glyph and the first
    /// row's icon and title let review shots check the grid.
    enum Anchor: Hashable {
        case format, formatDisclosure, citation, actions, glyph, query, rowIcon, rowTitle, selectedRow, results, status
        case delivery, systemButton, additionSave, searchChrome, footerChrome, emptyBody, resultsContent, flagMark
        case referenceRow(ItemRef), noticeAction(PickerCommand), trailingRowAction
        case citationQuote, citationText, citationDisclosure, referenceTitle(ItemRef), referenceActions(ItemRef)
        case recoveryAction(String)
        case addedMark(ItemRef), systemSelection, sidebarIcon(String), welcomeSelection, welcomeAppIcon
        /// A part the review shots measure against the picker's columns.
        case measure(String)
    }

    // From the engine.
    @Published private(set) var catalog: PickerOpenResult?
    @Published private(set) var state: PickerState?
    @Published var citationVerification: CitationVerification?
    @Published private(set) var formExamples: [FormOption] = []

    // The shell's own.
    @Published private(set) var query = "" {
        didSet { if query != oldValue { copiedScreenshot = false } }
    }
    @Published private(set) var practicing = false
    @Published private(set) var practiceResult: PickerPracticeResult?
    /// A practice citation finished: Welcome's Try it page shows it where it would land.
    var practiceCompleted: ((String) -> Void)?
    @Published private(set) var isOpening = false
    var isReloading: Bool { isOpening && opening?.reload == true }
    /// The opening's library is still being read: its loading card shows until it is.
    @Published private(set) var libraryLoading = false
    @Published private(set) var isDelivering = false
    @Published private(set) var isChangingFormat = false
    private enum Failure {
        case operation(Error)
        case libraryChoice(LibrarySources)
        case copy(String)
        case action
        case pageUnavailable(UInt64)
        case screenRecording(offersCopiedScreenshot: Bool)
        /// Settings opened for Screen Recording; macOS may need Ibis restarted.
        case screenRecordingRestart

        @MainActor var text: String? {
            switch self {
            case .operation(let error): pickerError(error)
            case .libraryChoice(let libraries): libraries.replacementProblem
            case let .copy(text): text
            case .action: PickerWords.text(.requestFailed)
            case .pageUnavailable(let page): PickerWords.text(.readerPageUnavailable, String(page))
            case .screenRecording: PickerWords.text(.screenRecordingRequired)
            case .screenRecordingRestart: PickerWords.text(.screenRecordingRestart)
            }
        }
    }

    @Published private var failure: Failure?
    @Published private var copiedScreenshot = false
    @Published private var readingScreen = false
    var canCaptureScreen = { ScreenSnip.canCapture }
    var captureScreen: (ScreenSnip) async throws -> CGImage? = { try await $0.capture() }
    private var screenSnip: ScreenSnip?
    private var screenSearch: Task<Void, Never>?
    private var screenTextFromClipboard = false
    private var shownPrompt: (UInt64, NoticePrompt)?
    private var availableNoticeOffers: [NoticePrompt] = []
    /// A staged update the next picker may offer to restart into.
    private var updateReady = false
    /// The newest crash report since Ibis first ran: the engine offers it until it is copied or dismissed.
    private(set) var crashReport: CrashReport?
    /// Copy Report: true once the report is on the clipboard.
    var copyCrashReport: (CrashReport) -> Bool = CrashReports.copy
    private var completedNoticeDeliveries: UInt64?
    var performNoticeOffer: ((NoticePrompt) -> Void)?
    /// The reference whose page and details are open in the popover.
    @Published private(set) var editingTarget: CitationTarget?
    private var promotedEditingOccurrence: UInt64?
    var editing: ItemRef? { editingTarget?.item }
    @Published private(set) var libraryUndo: SettingsUndo?
    @Published private(set) var explainingFormat: FormatExplanation?
    private var explanationTask: Task<Void, Never>?
    @Published private(set) var peek: ItemRef?
    @Published private(set) var renderedPeek: PickerPeek?
    private var previewPanel = false
    var openExternal: (URL) -> Bool = { NSWorkspace.shared.open($0) }
    @Published private var peekDestination: (url: URL, page: UInt64, item: ItemRef?)?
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
    @Published var doubleClickSends = true
    @Published var showItemType = true
    @Published var searchIcon: SearchIcon = .bird
    @Published var pickerSize: PickerSize = .standard
    /// Where the next opening sits on a display without a remembered move.
    var pickerPlacement: OpeningPlacement = .centre
    @Published var accent: Accent = .system
    @Published var textSize: TextSize = .default
    var smallSurprises = false
    @Published var formatMode: PickerFormatMode? { didSet { refreshPeek() } }
    @Published var formatQuery = ""
    var formatMenuOpen: Bool { formatMode != nil }
    @Published var keyboardHelpOpen = false
    var keepOpen: Bool {
        get { screen?.keepOpen == true }
        set { send(.setKeepOpen(on: newValue)) }
    }

    func toggleKeepOpen() {
        for case let (.setKeepOpen(on), _, _) in outbox.reversed() {
            keepOpen = !on
            return
        }
        if case let .setKeepOpen(on)? = inFlight { keepOpen = !on }
        else { keepOpen.toggle() }
    }

    var effectiveSize: PickerSize { screen?.size ?? pickerSize }
    @Published var openDocument: URL?
    var choosingForHome: Bool { panel?.pickingReferences == true }
    @Published private(set) var citationDetailsOpen = false
    /// The size the engine last confirmed, and the newest size step still waiting for it.
    private var savedSize: TextSize = .default
    private var sizeStep = 0

    private(set) var anchors: [Anchor: CGRect] = [:]
    @Published private(set) var measurements = PickerMeasurements()
    @Published private(set) var heightLimit = CGFloat(LayoutTokens.pickerResultsHeight)

    func limitHeight(to height: CGFloat) {
        if heightLimit != height { heightLimit = height }
    }

    func measure(_ frames: [Anchor: CGRect]) {
        anchors = frames
        let content = frames[.resultsContent] ?? .zero
        let next = PickerMeasurements(
            chromeHeight: (frames[.searchChrome]?.height ?? 0) + (frames[.footerChrome]?.height ?? 0),
            bodyHeight: frames[.emptyBody]?.height ?? content.height,
            list: frames[.results] ?? .zero,
            rows: Dictionary(uniqueKeysWithValues: frames.compactMap { anchor, rect in
                guard case let .referenceRow(item) = anchor else { return nil }
                return (item, rect.offsetBy(dx: -content.minX, dy: -content.minY))
            })
        )
        let geometryChanged = next.list.size != measurements.list.size || next.rows != measurements.rows
        if measurements != next { measurements = next }
        if geometryChanged, settled { revealHighlight() }
    }
    var choosingLibrary = false
    var file: URL?
    var historyEnabled = false
    weak var panel: PickerPanel?
    weak var searchField: NSTextField?
    weak var locatorField: NSTextField?
    /// A paste was copied instead for want of access; the app asks once.
    var needsPasteAccess: (() -> Void)?
    /// A citation reached the app: the menu bar item nods.
    var didDeliver: (() -> Void)?
    var birdLooksUp: (() -> Void)?
    /// The citation was copied rather than pasted; the text says what to do next.
    /// The receipt's words, its effect and the citation that was copied.
    var didReceiveDelivery: ((String, DeliveryEffect, String?) -> Void)?
    /// A receipt confirms each copy.
    var showCopyReceipt = true
    /// The copy receipt shows what it copied.
    var showCopiedText = true
    var didAppendProject: ((ProjectAppendUndo) -> Void)?
    /// Settings the picker saved itself, such as a text size from ⌘+.
    var didSaveSettings: ((SettingsResult) -> Void)?
    /// Review shots name an invented app instead of the one in front.
    var pinnedDestination: (name: String, decision: IbisDelivery)?

    private enum HiddenDraft {
        case empty
        case unconfirmed
        case retained(until: Date)
    }

    private let engine: EngineClient
    let legacyPeekPDF: Bool
    var needsLegacyPeekPDF: Bool { legacyPeekPDF || peekDestination != nil }

    var previewClient: PreviewClient { PreviewClient(engine: engine) }

    func refreshAfterPreviewCitation() {
        guard let opening else { return }
        Task { [weak self, engine] in
            guard let next = try? await engine.readFormat(for: opening),
                  let self, self.opening == opening else { return }
            self.apply(next)
        }
    }
    private let openPicker: (PickerOpenRequest) async throws -> PickerOpenResult
    private let libraryChange: (UInt64) async throws -> PickerOpenResult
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
    private var pendingLookup: PickerIntent?
    private var hiddenDraft = HiddenDraft.empty
    private struct ReturnDelivery {
        let copyOnly: Bool
        let shown: DeliveryPlan?
        let started = Diagnostics.timingStart()
    }
    private var outbox: [(intent: PickerIntent, delivery: ReturnDelivery?, searchStarted: ContinuousClock.Instant?)] = []
    private var pump: Task<Void, Never>?
    private var inFlight: PickerIntent?
    private var pendingReturn: (query: String, delivery: ReturnDelivery, runAction: Bool)?
    private var heldReturn: (press: UInt64, delivery: ReturnDelivery)?
    private var textRevision = 0
    private var resolvedReturn: ReturnDelivery?
    /// Each reference's details as last sent, until that intent's own reply
    /// arrives, so an older reply never overwrites what is being typed.
    private var sentDetails: [CitationTarget: PickerDetails] = [:]
    /// A locator kind chosen while the value is still blank: nothing is sent yet, but the field shows it.
    @Published private var chosenKind: [CitationTarget: LocatorTerm] = [:]
    private var delivery: UUID?
    private var projectDeliveryNotice: String?
    private var copyReceiptAlreadySpoken = false
    private var targetName: String?
    private var targetPID: Int32?
    private var wordDestination: AccessibilityWindow.WordDestination?
    private var pasteTargetChanged = false
    private var selectionSearch: String?
    @Published private(set) var selectionSeed = false
    private var editedDuringOpen = false
    private var copyPreservingSelection = false
    private let announcer = PickerAnnouncer()
    private static let appRun = UUID().uuidString.replacingOccurrences(of: "-", with: "").lowercased()
    private var formsTask: Task<Void, Never>?
    private var noticeExpiry: Task<Void, Never>?

    init(engine: EngineClient, file: URL? = nil, loginOffer: LoginOffer? = nil,
         openPicker: ((PickerOpenRequest) async throws -> PickerOpenResult)? = nil,
         libraryChange: ((UInt64) async throws -> PickerOpenResult)? = nil,
         writeCitation: ((PickerDeliverResult) -> UInt32)? = nil,
         acknowledgeNoticeShown: ((PickerIntent) async throws -> Void)? = nil,
         now: @escaping () -> Date = Date.init,
         nativePasteDecision: @escaping (Int32, Bool, Bool) -> IbisDelivery = ibis_native_paste_decision,
         legacyPeekPDF: Bool = ProcessInfo.processInfo.environment["IBIS_PREVIEW_PDFKIT"] == "1") {
        self.engine = engine
        self.legacyPeekPDF = legacyPeekPDF
        self.openPicker = openPicker ?? engine.open
        self.libraryChange = libraryChange ?? { try await engine.libraryChange(revision: $0) }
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

    var sections: [PickerSection] { state?.screen.sections ?? [] }
    var inPalette: Bool { state?.palette != nil }
    var rows: [PickerRow] { sections.flatMap(\.rows) }
    var highlight: ItemRef? { state?.highlight }
    private var queuedHighlight: ItemRef? {
        for case let (.highlight(item), _, _) in outbox.reversed() { return item }
        if case let .highlight(item)? = inFlight { return item }
        return nil
    }
    var peekRow: PickerRow? {
        guard let target = screen?.peekTarget, target.id == peek else { return nil }
        return target
    }
    var highlightCard: PickerSuggestion? { highlightHidden || isOpening ? nil : state?.suggestion }
    var waitsForHighlight: Bool { !highlightHidden && !isOpening && state?.suggestionPending == true }
    var resumed: String? { isOpening ? nil : state?.resumed }
    var citation: [PickerEntry] { practicing ? [] : state?.citation ?? [] }
    var added: [PickerEntry] { citation.filter(\.added) }
    var libraryReady: Bool { catalog?.libraries.first?.condition == .ready }
    /// Nothing is in flight for the query on screen, and its citation is formatted.
    var settled: Bool {
        pump == nil && outbox.isEmpty && state?.query == query && !isOpening && !libraryLoading && screen?.previewPending != true
    }
    var returnPending: Bool {
        guard opening != nil else { return false }
        if pendingReturn != nil || heldReturn != nil { return true }
        if let last = outbox.last(where: { !$0.intent.isPassive }) { return last.delivery != nil }
        if case .enter? = inFlight { return !isOpening }
        return resolvedReturn != nil
    }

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
    func entry(_ target: CitationTarget) -> PickerEntry? {
        let occurrence = target.occurrence ?? (target == editingTarget ? promotedEditingOccurrence : nil)
        return citation.first { $0.row.id == target.item && (occurrence == nil || $0.occurrence == occurrence) }
    }

    func citationTarget(for entry: PickerEntry) -> CitationTarget {
        // The editor opened from search keeps its identity when typing adds the reference.
        if let editingTarget, editingTarget.occurrence == nil, self.entry(editingTarget)?.target == entry.target {
            return editingTarget
        }
        return entry.target
    }
    func isAdded(_ item: ItemRef) -> Bool { added.contains { $0.row.id == item } }

    var screen: PickerScreen? { state?.screen }
    var formatScope: PickerFormatScope? { state?.formatScope }

    var deliveryTitle: String {
        if choosingForHome { return PickerWords.text(.useReferences) }
        return (optionHeld ? action(.copy)?.label : screen?.deliveryPlan.title) ?? ""
    }

    var deliveryShortTitle: String {
        (optionHeld ? screen?.copyShortTitle : screen?.deliveryPlan.shortTitle) ?? ""
    }

    var deliveryKey: String? { key(for: optionHeld ? .copy : .deliver)?.glyph }

    var resultSections: [PickerSection] { sections.filter { $0.kind != .chosen } }
    var showsList: Bool {
        !formatMenuOpen && !keyboardHelpOpen
            && (screen?.referenceList?.detail != nil || resultSections.contains { !$0.rows.isEmpty })
    }
    var showsFooter: Bool { screen?.showActionRow == true }
    var citationWarnings: String? {
        guard showsFooter, !practicing, !inPalette, let warnings = state?.screen.preview?.warnings, !warnings.isEmpty else { return nil }
        return warnings.map(\.text).joined(separator: "\n")
    }

    /// Native failures that cannot be included in an engine reply.
    var clientProblem: String? { failure?.text }
    func reportFailedAction() { failure = .action }

    @discardableResult
    func copyText(_ text: String, receipt: String = PickerWords.text(.copiedPaste)) -> Bool {
        guard withUtf8(text, { ibis_native_copy_text($0) }) else { return false }
        if showCopyReceipt {
            didReceiveDelivery?(receipt, .copied(reason: nil), showCopiedText ? text : nil)
        }
        return true
    }
    func dismissClientProblem() { failure = nil }
    /// An engine that could not be reached gets one way on: trying again.
    /// Screen Recording granted in Settings often takes effect only once Ibis restarts.
    var clientRecovery: (word: PickerWord, perform: () -> Void)? {
        if case .screenRecordingRestart? = failure { return (.restartIbis, ScreenSnip.relaunch) }
        guard case .operation(let error)? = failure, let link = error as? LinkError else { return nil }
        switch link {
        case .changed: return nil
        case .timedOut, .disconnected, .invalidFrame, .noEngine:
            return (.tryAgain, { [weak self] in
                self?.failure = nil
                self?.reload()
            })
        }
    }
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
        defer { restoreSearchFocus() }
        switch notice.action {
        case .fix:
            if let status = notice.status {
                runFix(status.fix, target: status.item.map { CitationTarget(item: $0, occurrence: status.occurrence) })
            }
        case .undo: undo()
        case .respond:
            if let output = notice.assistantOutput {
                reviewAssistantOutput(output)
            } else if let prompt = notice.prompt {
                // A crash report is answered only once it is on the clipboard; until then it stays offered.
                if prompt == .crashReport {
                    guard let crashReport, copyCrashReport(crashReport) else {
                        failure = .action
                        return
                    }
                }
                send(.noticeFeedback(feedback: .answered, opening: notice.opening, prompt: prompt))
            }
        case nil:
            // A notice offers starting over, an online step (or trying a
            // failed one again), or the Settings that turn one on.
            if notice.command == .startOver { startOver() }
            else if notice.command == .settings { panel?.openSettings?() }
            else if let command = notice.command,
                    [.lookupOnline, .enableOnlineLookup, .retractionCheck, .findFreeCopy, .deadLinkCheck, .archiveLink, .saveArchiveLink,
                     .addLookupBibtex, .addLookupZotero, .undoLookup].contains(command) {
                send(.online(command: command))
            }
        }
    }

    func dismissNotice(_ notice: PickerNotice) {
        if let output = notice.assistantOutput {
            send(.assistantOutput(decision: .reject, file: nil, id: output.id))
            restoreSearchFocus()
            return
        }
        if notice.kind == .onlineResult {
            send(.dismissOnlineResult)
            restoreSearchFocus()
            return
        }
        guard let prompt = notice.prompt else { return }
        send(.noticeFeedback(feedback: .dismissed, opening: notice.opening, prompt: prompt))
        restoreSearchFocus()
    }

    private func reviewAssistantOutput(_ output: PickerAssistantOutput) {
        if output.kind == .insert {
            send(.assistantOutput(decision: .review, file: nil, id: output.id))
            return
        }
        guard let panel else { return }
        let save = NSSavePanel()
        save.allowedContentTypes = [.zip]
        save.nameFieldStringValue = "references.zip"
        save.beginSheetModal(for: panel) { [weak self] response in
            if response == .OK, let path = save.url?.path {
                self?.send(.assistantOutput(decision: .review, file: path, id: output.id))
            }
        }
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

    /// The newest crash report, offered quietly in the next picker, never as an
    /// alert that would take focus from it.
    func offerCrashReport(_ report: CrashReport?) {
        guard report != crashReport else { return }
        crashReport = report
        updateNoticeContext()
    }

    func updateNoticeContext() {
        guard opening != nil, libraryReady, !isOpening, !practicing else { return }
        let deliveries = completedNoticeDeliveries ?? loginOffer?.completedDeliveries ?? 0
        var offers = availableNoticeOffers
        if updateReady, !offers.contains(.restartToUpdate) { offers.insert(.restartToUpdate, at: 0) }
        send(.noticeContext(completedDeliveries: deliveries, crashReport: crashReport?.written, offers: offers))
    }

    var searchVisible: Bool { screen?.searchPrompt != nil || isOpening && !practicing }
    var showsSearchOptions: Bool {
        screen?.filters.isEmpty == false || !scopeSuggestions.isEmpty
    }
    var scopeSuggestions: [PickerScopeSuggestion] {
        state?.query == query ? screen?.scopeSuggestions ?? [] : []
    }
    /// The highlighted search result, when the last online check flagged it.
    var flaggedRow: PickerRow? {
        guard !query.isEmpty, !inPalette, !practicing, let highlight else { return nil }
        return rows.first { $0.id == highlight && $0.flag != nil }
    }
    /// The day's tip, before anything is typed.
    var tipNotice: PickerNotice? {
        guard let notice = engineNotice, notice.placement == .card, query.isEmpty, !inPalette, !practicing else { return nil }
        return notice
    }
    var showsCitationShelf: Bool {
        showsFooter && !inPalette && !practicing
            && (screen?.preview != nil || screen?.previewPending == true || !added.isEmpty)
    }

    // Keep the last rendered line in place during a search and while the
    // engine formats the highlighted citation. Neither is actionable then.
    var citationShelfPending: Bool { state?.query != query || screen?.previewPending == true }
    var canOpenCitationDetails: Bool {
        showsCitationShelf && screen?.shelf != nil && !citationShelfPending && !isOpening && !isDelivering
    }

    var resultsHeight: CGFloat {
        min(max(1, measurements.bodyHeight), max(1, heightLimit - measurements.chromeHeight))
    }

    var contentHeight: CGFloat {
        min(heightLimit, max(1, measurements.chromeHeight + measurements.bodyHeight))
    }

    var resultsLayout: PickerResultsLayout { currentLayout() }

    /// A second arrow can arrive before SwiftUI draws the preceding reveal.
    var navigationLayout: PickerResultsLayout { currentLayout(offset: revealRequest) }

    private func currentLayout(offset: CGFloat? = nil) -> PickerResultsLayout {
        PickerResultsLayout(order: rows.map(\.id), rows: measurements.rows,
                            contentHeight: measurements.bodyHeight, viewport: measurements.list,
                            offset: offset ?? resultsOffset)
    }

    // MARK: Opening and closing

    func capturePolicy(_ request: PickerCapturePolicyRequest) async -> PasteChoice? {
        await dismissal?.value
        return try? await engine.capturePolicy(request)
    }

    /// Opens for the app in front. `capture` reads its site and, once, the
    /// short text selected there, which becomes the search (K5).
    func present(app: String?, name: String? = nil, pid: Int32? = nil, identity: String? = nil,
                 historyDocument: PickerHistoryDocument? = nil,
                 wordDestination: AccessibilityWindow.WordDestination? = nil,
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
        self.wordDestination = wordDestination
        pasteTargetChanged = false
        pasteDecision = nil
        open(PickerOpenRequest(app: app, appRun: Self.appRun, editor: nil, file: file?.path, historyDocument: historyDocument, identity: identity, language: PickerWords.language,
                               presentation: initialPresentation(),
                               reload: nil, resume: true, rowsFirst: true, site: site, summoned: true))
    }

    var editorRequest: String? { opening?.editor }

    func presentForEditor(_ request: String) {
        dismiss()
        copyPreservingSelection = false
        query = ""
        catalog = nil
        state = nil
        failure = nil
        targetName = nil
        targetPID = nil
        wordDestination = nil
        pasteTargetChanged = false
        pasteDecision = nil
        open(PickerOpenRequest(app: nil, appRun: nil, editor: request, file: file?.path, historyDocument: nil, identity: nil,
                               language: PickerWords.language, presentation: nil,
                               reload: nil, resume: false, rowsFirst: true, site: nil, summoned: true))
    }

    func reload() {
        guard let opening else { return }
        open(PickerOpenRequest(app: opening.app, appRun: opening.appRun, editor: opening.editor, file: file?.path,
                               historyDocument: opening.historyDocument, identity: opening.identity, language: opening.language,
                               presentation: opening.editor == nil ? initialPresentation() : nil,
                               reload: true, resume: true, rowsFirst: opening.rowsFirst, site: opening.site, summoned: false))
        reconcileKeyboardFocus()
    }

    func useSavedLibrary() {
        endPractice()
        file = nil
        failure = nil
        guard let opening else { return }
        catalog = nil
        state = nil
        open(PickerOpenRequest(app: opening.app, appRun: opening.appRun, editor: opening.editor, file: nil,
                               historyDocument: opening.historyDocument, identity: opening.identity, language: opening.language,
                               presentation: opening.editor == nil ? initialPresentation() : nil,
                               reload: nil, resume: true, rowsFirst: opening.rowsFirst, site: opening.site, summoned: false))
    }

    func reportLibraryChoice(_ libraries: LibrarySources) { failure = .libraryChoice(libraries) }

    func showLibraryUndo(_ receipt: SettingsUndo?) {
        libraryUndo = receipt
        guard let receipt else { return }
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(receipt.seconds))
            if self?.libraryUndo?.token == receipt.token { self?.libraryUndo = nil }
        }
    }

    func undoLibraryChoice() {
        guard let receipt = libraryUndo, !isDelivering, !choosingLibrary else { return }
        libraryUndo = nil
        choosingLibrary = true
        Task {
            defer { choosingLibrary = false }
            do {
                let saved = try await engine.changeSettings(.undoReset(token: receipt.token))
                didSaveSettings?(saved)
                useSavedLibrary()
            } catch { failure = .operation(error) }
        }
    }

    private func open(_ request: PickerOpenRequest, copyReceiptSpoken: Bool = false) {
        closeWhyFormat(refocus: false)
        setPeek(nil)
        announcer.cancel()
        if copyReceiptSpoken { copyReceiptAlreadySpoken = true }
        pendingReturn = nil
        heldReturn = nil
        resolvedReturn = nil
        opening = request
        openedOnlyForPractice = false
        openingTask?.cancel()
        let dismissal = dismissal
        isOpening = true
        libraryLoading = false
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
                inFlight = nil
                sentDetails = [:]
                chosenKind = [:]
                let opened = try await openPicker(request)
                try Task.checkCancellation()
                libraryLoading = opened.libraries.first?.condition == .loading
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
                catalog = opened
                appearance = opened.appearance
                accent = opened.accent
                doubleClickSends = opened.doubleClickSends
                showItemType = opened.showItemType
                searchIcon = opened.searchIcon
                pickerSize = opened.pickerSize
                pickerPlacement = opened.pickerPlacement
                density = opened.density
                textSize = opened.textSize
                savedSize = opened.textSize
                previewPanel = opened.previewPanel
                isOpening = false
                query = presented.query
                announce(opened.state)
                apply(presented)
                let updated = presentation()
                if context.copy != updated.copy { send(.presentation(presentation: updated)) }
                shownPrompt = nil
                updateNoticeContext()
                if resumed { revealHighlight() }
                let pending = pendingReturn.take()
                if let intent = pendingLookup.take() {
                    send(intent)
                } else {
                    if let typed { searchInput(typed) }
                    else if let selection, !resumed, libraryReady || libraryLoading { type(selection, selectionSeed: true) }
                    if let pending, pending.query == query {
                        queueEnter(pending.delivery, runAction: pending.runAction)
                    }
                }
                if libraryLoading {
                    let completed = try await libraryChange(opened.revision)
                    try Task.checkCancellation()
                    guard completed.revision == catalog?.revision else { return }
                    libraryLoading = false
                    catalog = completed
                    if completed.state.revision > (state?.revision ?? 0) { apply(completed.state) }
                    if completed.state.resumed != nil { revealHighlight() }
                    updateNoticeContext()
                    finishHeldReturn()
                }
            } catch {
                guard !Task.isCancelled else { return }
                isOpening = false
                libraryLoading = false
                pendingReturn = nil
                heldReturn = nil
                if let editor = request.editor, editorRequest == editor {
                    panel?.editorRequestEnded(editor)
                    return
                }
                failure = .operation(error)
            }
        }
    }

    func dismiss(forDelivery: Bool = false) {
        openDocument = nil
        announcer.cancel()
        copyReceiptAlreadySpoken = false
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
        pendingLookup = nil
        opening = nil
        openedOnlyForPractice = false
        highlightHidden = true
        if state?.suggestion != nil { state = catalog?.state }
        openingTask?.cancel()
        libraryLoading = false
        if wasOpen { hiddenDraft = wasEditor ? .empty : .unconfirmed }
        if wasOpen && !forDelivery {
            let previousDismissal = dismissal
            let openingTask = openingTask
            let pendingIntents = pump
            let shown = takeShownNotice()
            let hasQuery = !discardSeed && !query.isEmpty
            let composing = !wasPracticing && composingText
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
        heldReturn = nil
        resolvedReturn = nil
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
        noticeExpiry?.cancel()
        noticeExpiry = nil
        formatMode = nil
        keyboardHelpOpen = false
        citationDetailsOpen = false
        if !forDelivery {
            ibis_native_cancel()
            delivery = nil
            isDelivering = false
        }
    }

    func applySettings(_ settings: SettingsResult) {
        smallSurprises = settings.preferences.smallSurprises
        showCopyReceipt = settings.preferences.showCopyReceipt
        showCopiedText = settings.preferences.showCopiedText
        appearance = settings.preferences.appearance
        density = settings.preferences.density
        doubleClickSends = settings.preferences.doubleClickSends
        showItemType = settings.preferences.showItemType
        searchIcon = settings.preferences.searchIcon
        pickerSize = settings.preferences.pickerSize
        pickerPlacement = settings.preferences.pickerPlacement
        accent = settings.preferences.accent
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
                                  targetName: pinnedDestination?.name ?? targetName, wordPane: nil,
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
        wordDestination = nil
        pasteTargetChanged = false
        pasteDecision = nil
        opening = PickerOpenRequest(app: nil, appRun: nil, editor: nil, file: nil, historyDocument: nil, identity: nil, language: PickerWords.language,
                                    presentation: nil, reload: nil, resume: false, rowsFirst: true, site: nil, summoned: nil)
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
                }
                consumePracticeReturn()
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
        inFlight = nil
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
                    if let citation = reply.completed { practiceCompleted?(citation) }
                }
            } catch {
                guard !Task.isCancelled else { return }
                failure = .operation(error)
            }
            await drain()
        }
    }

    // MARK: Intents

    func composingSearch() {
        textRevision &+= 1
        pendingReturn = nil
        heldReturn = nil
        resolvedReturn = nil
        outbox.removeAll { $0.delivery != nil }
    }

    func searchInput(_ text: String) {
        if formatMenuOpen {
            formatQuery = text
            closeWhyFormat(refocus: false)
            return
        }
        if smallSurprises, !inPalette, query != text, text.caseInsensitiveCompare("ibis") == .orderedSame { birdLooksUp?() }
        type(text)
    }

    var displayedQuery: String { query.components(separatedBy: .newlines).joined(separator: " ") }

    /// The search field displays one line. Keep pasted record separators for the importer.
    func pasteMultiline(_ text: String, replacing selection: NSRange) -> Bool {
        guard text.rangeOfCharacter(from: .newlines) != nil else { return false }
        let source = query as NSString
        guard selection.location <= source.length, selection.length <= source.length - selection.location else { return false }
        type(source.replacingCharacters(in: selection, with: text))
        return true
    }

    func type(_ text: String, selectionSeed: Bool = false) {
        guard text != query else { return }
        textRevision &+= 1
        if readingScreen { cancelScreenSearch() }
        if isOpening { editedDuringOpen = true }
        highlightHidden = true
        self.selectionSeed = selectionSeed
        query = text
        pendingReturn = nil
        failure = nil
        send(.type(query: text))
    }

    func runWhenOpened(_ command: PickerCommand) async {
        let generation = openingGeneration
        await openingTask?.value
        guard generation == openingGeneration else { return }
        run(command)
    }

    // Shift+F10 inside Commands needs the restored screen's menu and anchor.
    func closePaletteForRowMenu(_ item: ItemRef) {
        send(.closePalette)
        let generation = openingGeneration
        Task { [weak self, pump] in
            await pump?.value
            guard let self, generation == openingGeneration, settled, !inPalette,
                  screen?.rowMenuTarget == item, panel?.pickerIsOpen == true else { return }
            run(.rowMenu)
        }
    }

    func searchFromScreen() {
        guard !isSearchingScreen, panel?.pickerIsOpen == true else { return }
        if canCaptureScreen() {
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

    /// Opens Screen Recording in System Settings and offers a restart until
    /// macOS lets Ibis capture; a grant that works at once clears the offer.
    static var showedAutomation = false

    func allowScreenRecording() {
        ScreenSnip.openSettings()
        failure = .screenRecordingRestart
        Task { [weak self] in
            for _ in 0..<120 {
                try? await Task.sleep(for: .seconds(1))
                guard let self, case .screenRecordingRestart? = self.failure else { return }
                if canCaptureScreen() {
                    self.failure = nil
                    return
                }
            }
        }
    }

    private func startScreenSearch(copied: Bool) {
        guard !isSearchingScreen, let panel, panel.pickerIsOpen else { return }
        pendingReturn = nil
        heldReturn = nil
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
                        image = try await captureScreen(snip)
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
                // Screen Recording taken away during a capture asks for it again.
                if Task.isCancelled { return }
                if snip != nil, !canCaptureScreen() { showScreenRecordingChoices() } else { failure = .operation(error) }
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
    func send(_ intent: PickerIntent) { enqueue(intent) }

    private func enqueue(_ intent: PickerIntent, returning delivery: ReturnDelivery? = nil) {
        guard opening != nil, !isOpening, !isDelivering else { return }
        guard practicing ? intent.practiceRequest != nil
            : delivery != nil || libraryReady || libraryLoading || inPalette || intent.opensPalette ||
                intent.isNoticeFeedback || intent.isAddition || intent.isSurface else { return }
        if !intent.isPassive {
            pendingReturn = nil
            heldReturn = nil
        }
        if case let .details(details, _, _, _) = intent, let target = intent.detailsTarget { sentDetails[target] = details }
        let searchStarted: ContinuousClock.Instant? = if case .type = intent { Diagnostics.timingStart() } else { nil }
        if let last = outbox.last, intent.replacesAdjacent(last.intent) {
            outbox[outbox.count - 1] = (intent, delivery, searchStarted)
        } else {
            outbox.append((intent, delivery, searchStarted))
        }
        guard pump == nil else { return }
        pump = Task { [weak self] in await self?.drain() }
    }

    private func drain() async {
        // Rows come first; ask for their preview when no input is waiting.
        var askedForPreview = false
        var paletteEffect: (effect: PickerEffect, query: String, highlight: ItemRef?)?
        var referenceListDelivery: (copyOnly: Bool, plan: DeliveryPlan)?
        while !Task.isCancelled {
            if outbox.isEmpty {
                guard resolvedReturn == nil, !askedForPreview, opening != nil, !isOpening, !practicing,
                      state?.screen.previewPending == true else { break }
                askedForPreview = true
                outbox.append((.preview, nil, nil))
            }
            let (intent, delivery, searchStarted) = outbox.removeFirst()
            // Later input supersedes Return, including while its reply is in flight.
            if !intent.isPassive {
                resolvedReturn = nil
                paletteEffect = nil
            }
            if delivery != nil, outbox.contains(where: { !$0.intent.isPassive }) ||
                opening == nil || isOpening || isSearchingScreen || composingText { continue }
            if case .preview = intent {} else { askedForPreview = false }
            let submittedText = textRevision
            inFlight = intent
            defer { if !Task.isCancelled { inFlight = nil } }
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
                if delivery != nil, submittedText != textRevision { continue }
                // A reply to the newest details sent for a reference ends its wait.
                if let target = intent.detailsTarget, !outbox.contains(where: { $0.intent.detailsTarget == target }) {
                    sentDetails[target] = nil
                }
                // An accepted action belongs to the click even if the picker has since hidden.
                if case let .noticeFeedback(.answered, _, prompt) = intent {
                    if prompt == .openAtLogin { loginOffer?.register() }
                    performNoticeOffer?(prompt)
                }
                if opening != nil, !isOpening {
                    let currentQuery = state?.query == query
                    switch intent {
                    case .referenceList where currentQuery:
                        if let plan = screen?.referenceList?.plan {
                            referenceListDelivery = (optionHeld, plan)
                        }
                        setPeek(nil)
                        closeEditing(refocus: false)
                    case _ where intent.isPassive: break
                    default: referenceListDelivery = nil
                    }
                    // A command that closes the palette restores its search.
                    let appliedIntent: PickerIntent = if delivery != nil, inPalette, next.palette == nil {
                        .runPalette(item: nil)
                    } else { intent }
                    if next.revision >= (state?.revision ?? 0) || practicing {
                        apply(next, after: appliedIntent)
                        if next.query == query {
                            Diagnostics.timing("input-to-rows", since: searchStarted,
                                               word: opening?.app?.lowercased() == "com.microsoft.word")
                        }
                    }
                    // What the palette or Return asks waits until the search settles on the
                    // same query and highlight; a row menu's copy or open happens now.
                    if let effect = next.effect, next.revision == state?.revision {
                        switch intent {
                        case .runPalette, .enter:
                            if currentQuery, delivery == nil || !outbox.contains(where: { !$0.intent.isPassive }) {
                                paletteEffect = (effect, next.query, next.highlight)
                            }
                        case .rowAction(_, let item): performEffect(effect, item: item)
                        default: performEffect(effect)
                        }
                    }
                    if case .move = intent { revealHighlight() }
                    if let delivery, !composingText, !outbox.contains(where: { !$0.intent.isPassive }) {
                        if let press = next.heldReturn {
                            heldReturn = (press, delivery)
                            finishHeldReturn()
                        } else if next.deliver, next.revision == state?.revision {
                            resolvedReturn = delivery
                        }
                    }
                }
            } catch {
                guard !Task.isCancelled else { return }
                guard opening != nil, !isOpening else { continue }
                if intent.isPassive, !(error as? LinkError == .changed) { continue }
                resolvedReturn = nil
                referenceListDelivery = nil
                if error as? LinkError == .changed, practicing {
                    endPractice()
                    failure = .operation(error)
                    return
                }
                failure = .operation(error)
                pendingReturn = nil
                heldReturn = nil
                // A refused search or move can leave a different row highlighted.
                outbox.removeAll {
                    $0.intent == .add || $0.intent == .toggleHighlighted || ($0.delivery != nil && intent != .preview)
                }
                if let target = intent.detailsTarget { sentDetails[target] = nil }
                // The engine started a new session: show the citation it took back
                // rather than one it no longer holds.
                if error as? LinkError == .changed, let opening {
                    if let editor = opening.editor {
                        panel?.editorRequestEnded(editor)
                        return
                    }
                    open(PickerOpenRequest(app: opening.app, appRun: opening.appRun, editor: nil, file: opening.file, historyDocument: opening.historyDocument, identity: opening.identity,
                                           language: opening.language, presentation: initialPresentation(),
                                           reload: nil, resume: true, rowsFirst: opening.rowsFirst, site: opening.site, summoned: false))
                    return
                }
            }
        }
        pump = nil
        refreshPeek()
        if let delivery = resolvedReturn.take(), !Task.isCancelled {
            deliverCitation(copyOnly: delivery.copyOnly, shown: delivery.shown, started: delivery.started)
            return
        }
        if let list = referenceListDelivery, !Task.isCancelled, settled {
            pendingReturn = nil
            deliverCitation(copyOnly: list.copyOnly, shown: list.plan)
            return
        }
        if let paletteEffect, settled, query == paletteEffect.query, highlight == paletteEffect.highlight {
            performEffect(paletteEffect.effect)
        }
        consumePracticeReturn()
    }

    private func consumePracticeReturn() {
        guard practicing, settled, pendingReturn.take()?.query == query else { return }
        completePractice()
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
            case .add?, .openPalette?, .closePalette?, .clearSearch?, .referenceList?, .removeFilter?, .runPalette?, .reopenLast?,
                 .lookupPdf?, .lookupText?:
                selectionSeed = false
                query = next.query
            default: break
            }
        }
        if let editingTarget, editingTarget.occurrence == nil, promotedEditingOccurrence == nil {
            promotedEditingOccurrence = next.citation.first { $0.row.id == editingTarget.item }?.occurrence
        }
        state = next
        scheduleNoticeExpiry(next.screen.notice)
        if !showsList || (previous?.palette != nil) != inPalette { resetResultsScroll() }
        if let editingTarget, entry(editingTarget) == nil { closeEditing(refocus: false) }
        if previous?.format != next.format || previous?.formatScope != next.formatScope {
            renderedPeek = nil
        }
        if previous?.citation != next.citation || previous?.formatScope != next.formatScope || previous?.format != next.format {
            closeWhyFormat(refocus: false)
        }
        refreshPeek()
        if let editingTarget { examples(for: editingTarget) }
        announce(next)
    }

    private func announce(_ next: PickerState) {
        var skipNotice = false
        if copyReceiptAlreadySpoken, let notice = next.screen.notice,
           notice.kind == .copy, notice.remainingMs != nil {
            skipNotice = true
            copyReceiptAlreadySpoken = false
        }
        announcer.update(next.announcement, query: next.query, skipNotice: skipNotice) { [weak self] in $0.post(in: self) }
    }

    func move(_ step: Int) {
        send(.move(step: Int64(step)))
    }

    func highlight(_ item: ItemRef) {
        guard item != (queuedHighlight ?? highlight) else { return }
        send(.highlight(item: item))
    }

    func add() {
        guard !isSearchingScreen, !practicing, editing == nil, !inPalette else { return }
        send(.add)
        NSHapticFeedbackManager.defaultPerformer.perform(.alignment, performanceTime: .now)
        // Until the engine clears the field, typing starts the next search.
        selectSearch()
    }

    func toggleHighlighted() {
        guard !isSearchingScreen, !practicing, editing == nil, !inPalette else { return }
        send(.toggleHighlighted)
        selectSearch()
    }

    private func selectSearch() {
        focusSearch(caretAtEnd: false)
        searchField?.currentEditor()?.selectAll(nil)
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

    func remove(_ target: CitationTarget) {
        send(.remove(item: target.item, occurrence: entry(target)?.occurrence ?? target.occurrence))
        focusSearch()
    }

    /// The engine owns the notice lifetime. The timer requests another screen when it elapses.
    private func scheduleNoticeExpiry(_ notice: PickerNotice?) {
        noticeExpiry?.cancel()
        noticeExpiry = nil
        guard !practicing, let notice, let remaining = notice.remainingMs else { return }
        noticeExpiry = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(Int64(remaining)))
            guard !Task.isCancelled, let self, engineNotice?.id == notice.id else { return }
            send(.refreshNotice)
        }
    }

    func interactWithNotice(_ id: UInt64, paused: Bool) {
        send(.noticeInteraction(id: id, paused: paused))
    }

    func setOptionHeld(_ held: Bool) {
        guard optionHeld != held else { return }
        optionHeld = held
    }

    func reorder(_ target: CitationTarget, by step: Int) {
        guard let occurrence = entry(target)?.occurrence else { return }
        send(.reorder(item: target.item, occurrence: occurrence, step: Int64(step)))
    }

    func repeatReference(_ target: CitationTarget) {
        if let occurrence = entry(target)?.occurrence { send(.repeat(occurrence: occurrence)) }
    }
    func undo() {
        send(.undo)
    }
    func redo() {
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
        deliverCitation(copyOnly: true, shown: screen?.deliveryPlan, bibliography: true)
    }

    func deliverBibliography() {
        guard settled, screen?.preview?.entry != nil else { return }
        deliverCitation(copyOnly: false, shown: screen?.deliveryPlan, bibliography: true)
    }
    func keepOrder(_ on: Bool) { send(.keepOrder(on: on)) }

    /// A reference's details as the popover shows them: what was last sent
    /// while its reply is on the way, else what the engine holds.
    func details(for item: ItemRef) -> PickerDetails {
        guard let entry = entry(item) else { return .empty }
        return details(for: citationTarget(for: entry))
    }

    func details(for target: CitationTarget) -> PickerDetails {
        let entry = entry(target)
        return sentDetails[entry?.target ?? target] ?? sentDetails[target] ?? entry?.details ?? .empty
    }

    /// The locator kind shown: one chosen on a blank value waits here until a value is typed.
    func locatorKind(for item: CitationTarget) -> LocatorTerm {
        if let term = chosenKind[item] ?? details(for: item).locator?.term { return term }
        switch entry(item)?.row.itemType {
        case "broadcast", "motion_picture", "song": return .timestamp
        case "legislation", "regulation": return .section
        default: return .page
        }
    }

    func changeDetails(_ item: CitationTarget, to details: PickerDetails, keepSearch: Bool = false) {
        guard let entry = entry(item), details != self.details(for: item) else { return }
        if !entry.added, !keepSearch { query = "" }
        send(.details(details: details, item: item.item, keepSearch: keepSearch ? true : nil, occurrence: entry.occurrence))
    }

    /// A new kind on a blank locator is kept until a value is typed; with a value it is sent.
    func chooseLocatorKind(_ item: CitationTarget, _ term: LocatorTerm) {
        let current = details(for: item)
        guard let value = current.locator?.value, !value.isEmpty else {
            chosenKind[item] = term
            return
        }
        chosenKind[item] = nil
        changeDetails(item, to: current.with(locator: Locator(term: term, value: value)))
    }

    func changeLocator(_ item: CitationTarget, value: String) {
        let term = locatorKind(for: item)
        if !value.isEmpty { chosenKind[item] = nil }
        changeDetails(item, to: details(for: item).with(locator: Locator(term: term, value: value)))
    }

    /// Delete in an empty search removes the last added reference. Undo returns it.
    func deleteInEmptyField() -> Bool {
        guard query.isEmpty, let last = added.last else { return false }
        remove(last.target)
        return true
    }

    /// Execute the first applicable step using the current native controls.
    func escape(returningToSearch: Bool = false) -> Bool {
        // These operations belong to AppKit and can precede the first engine screen.
        if readingScreen { cancelScreenSearch(); return true }
        guard let screen else { return escapeClientProblem() }
        for step in screen.escapeSteps {
            switch step {
            case .popover:
                if keyboardHelpOpen { keyboardHelpOpen = false; focusSearch(); return true }
                if formatMenuOpen { closeFormatMenu(); return true }
                if editing != nil { closeEditing(); return true }
                if explainingFormat != nil { closeWhyFormat(); return true }
            case .details:
                if citationDetailsOpen { closeCitationDetails(); return true }
            case .peek:
                if peek != nil { peekOverride = false; setPeek(nil); return true }
            case .palette:
                if escapeClientProblem() { return true }
                if inPalette { send(.closePalette); focusSearch(); return true }
            case .query:
                if returningToSearch, searchVisible, searchField != nil { focusSearch(); return true }
                if !practicing, !query.isEmpty { clearSearch(); return true }
            case .draft:
                guard !practicing else { continue }
                let latestDraftIntent = outbox.last(where: { $0.intent.canChangeDraft })?.intent ?? inFlight
                if latestDraftIntent == .clearDraft { continue }
                if screen.hasDraft {
                    send(.clearDraft)
                    focusSearch()
                    return true
                }
                if latestDraftIntent?.canChangeDraft == true, let pump {
                    let generation = openingGeneration
                    Task { [weak self] in
                        await pump.value
                        guard let self, openingGeneration == generation, query.isEmpty,
                              let panel, panel.isKeyWindow else { return }
                        if !escape() { panel.dismiss() }
                    }
                    return true
                }
            case .dismiss:
                return false
            }
        }
        return false
    }

    private func escapeClientProblem() -> Bool {
        guard clientProblem != nil else { return false }
        dismissClientProblem()
        restoreSearchFocus()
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

    private var composingText: Bool {
        [searchField, locatorField].contains { ($0?.currentEditor() as? NSTextView)?.hasMarkedText() == true }
    }

    // Either the event or the Enter reply can arrive first. Consume their
    // matching target once, without submitting another Enter.
    private func finishHeldReturn() {
        guard !libraryLoading, let held = heldReturn.take(), let completed = catalog?.state,
              completed.heldReturn == held.press, completed.deliver, completed.query == query,
              completed.screen.preview?.ticket == state?.screen.preview?.ticket else { return }
        if pump != nil {
            resolvedReturn = held.delivery
        } else {
            deliverCitation(copyOnly: held.delivery.copyOnly, shown: held.delivery.shown, started: held.delivery.started)
        }
    }

    /// Return follows the engine's action once it has caught up.
    /// ⌥Return copies it instead of pasting.
    func deliver(copyOnly: Bool = false, runAction: Bool = false) {
        guard opening != nil, !isDelivering, !isSearchingScreen, !composingText, !returnPending else { return }
        let delivery = ReturnDelivery(copyOnly: copyOnly || optionHeld, shown: screen?.deliveryPlan)
        if (choosingForHome && screen?.enterAction == .deliver) || (settled && !practicing && !runAction) {
            deliverCitation(copyOnly: delivery.copyOnly, shown: delivery.shown, started: delivery.started)
        } else if isOpening || practicing {
            pendingReturn = (query, delivery, runAction)
            consumePracticeReturn()
        } else {
            queueEnter(delivery, runAction: runAction, seen: state?.query == query ? highlight : nil)
        }
    }

    private func queueEnter(_ delivery: ReturnDelivery, runAction: Bool = false, seen: ItemRef? = nil,
                            clicked: ItemRef? = nil, page: PickerEnterPage? = nil) {
        enqueue(.enter(clicked: clicked, page: page, runAction: runAction, seen: seen), returning: delivery)
    }

    private func deliverCitation(copyOnly: Bool, shown: DeliveryPlan?, bibliography: Bool = false,
                                 started: ContinuousClock.Instant? = Diagnostics.timingStart()) {
        guard let opening, !isDelivering, !isSearchingScreen, !composingText else { return }
        if choosingForHome {
            guard settled, !citation.isEmpty, let panel, let open = panel.openHome else { return }
            let references = citation.map { HomeReference(item: $0.row.id, title: $0.row.title) }
            panel.dismiss()
            open(references)
            return
        }
        guard !practicing, canRun(copyOnly ? .copy : .deliver), let preview = state?.screen.preview else { return }
        let toEditor = editorRequest != nil
        let footer = pasteDecision
        let document = openDocument
        let wasPinned = keepOpen
        if !toEditor { refreshPasteDecision(updateNotice: false) }
        let refusal = pasteDecision?.copyReason
        let action = shown?.action ?? .copy
        let intent: DeliveryIntent = if copyOnly {
            bibliography ? .copyBibliography : .copy
        } else if bibliography {
            .returnBibliography(refusal: refusal, shown: action, shownReason: shown?.reason)
        } else {
            .return(refusal: refusal, shown: action, shownReason: shown?.reason)
        }
        let writeCitation = toEditor ? nil : beginCitationWrite()
        let attempt = UUID()
        let submittedText = textRevision
        let wordDestination = self.wordDestination
        delivery = attempt
        projectDeliveryNotice = nil
        isDelivering = true
        // The engine pastes only on the first claim of this id, in any process.
        let request = PickerDeliverRequest(contentHash: preview.contentHash,
                                           delivery: attempt.uuidString.replacingOccurrences(of: "-", with: "").lowercased(),
                                           intent: intent, ticket: preview.ticket)
        Task { [self] in
            var reopen = false
            var copyReceiptSpoken = false
            do {
                let result = try await engine.deliver(request, started: started, wordDestination: { [weak self] in
                    guard self?.delivery == attempt else { return nil }
                    return wordDestination?.active
                }, write: { [weak self] grant in
                    guard let self, self.delivery == attempt, self.opening != nil, !self.composingText,
                          self.textRevision == submittedText,
                          self.state?.screen.preview?.ticket == request.ticket else { return 0 }
                    let receipt: UInt32
                    if let editor = grant.editor {
                        let copied = editor.copy ? self.beginCitationWrite()?(grant) ?? 0 : 0
                        receipt = grant.plan.action == .sendToEditor ? 1 : copied
                    } else {
                        // Word may take it as a live citation: the clipboard waits.
                        if grant.word != nil {
                            receipt = WordPane.held
                        } else {
                            receipt = writeCitation?(grant) ?? 0
                        }
                        if receipt != 0 || grant.destinationSend != nil { self.panel?.dismiss(forDelivery: true) }
                    }
                    if receipt != 0 || grant.destinationSend != nil {
                        if let append = grant.projectAppend { self.didAppendProject?(append) }
                        self.projectDeliveryNotice = grant.projectNotice
                    }
                    return receipt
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
                    if result.fix == .allowAutomation, !Self.showedAutomation {
                        Self.showedAutomation = true
                        Self.openPrivacy("Privacy_Automation")
                    }
                    if panel?.pickerIsOpen == false { didReceiveDelivery?(result.text, result.effect, nil) }
                    // The engine drops a preview whose write failed: fetch a new ticket for the next Return.
                    await refreshState(attempt)
                } else {
                    switch result.effect {
                    case .pasteSent, .wordInserted, .copied, .destinationSent: reopen = !toEditor
                    default: break
                    }
                    let willReopen = reopen && wasPinned && panel?.pickerIsOpen == false
                    if result.show {
                        let text = [result.text, projectDeliveryNotice].compactMap { $0 }.joined(separator: " ")
                        if case .copied = result.effect, willReopen {
                            copyReceiptSpoken = true
                            if projectDeliveryNotice != nil || result.fix != nil {
                                didReceiveDelivery?(text, result.effect, nil)
                            } else {
                                NoticeHUD.announce([text, result.copiedText].compactMap { $0 }.joined(separator: " "))
                            }
                        } else {
                            didReceiveDelivery?(text, result.effect, projectDeliveryNotice == nil ? result.copiedText : nil)
                        }
                    } else if let projectDeliveryNotice {
                        didReceiveDelivery?(projectDeliveryNotice, result.effect, nil)
                    }
                    didDeliver?()
                    if result.fix == .allowPaste {
                        needsPasteAccess?()
                    } else if result.fix == .allowAutomation, !Self.showedAutomation {
                        // Once a launch: the receipt keeps saying where the switch is.
                        Self.showedAutomation = true
                        Self.openPrivacy("Privacy_Automation")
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
                if reopen, wasPinned, panel?.pickerIsOpen == false {
                    openDocument = document
                    open(PickerOpenRequest(app: opening.app, appRun: opening.appRun, editor: nil,
                                           file: opening.file, historyDocument: opening.historyDocument,
                                           identity: opening.identity, language: opening.language,
                                           presentation: initialPresentation(), reload: nil, resume: true,
                                           rowsFirst: opening.rowsFirst, site: opening.site, summoned: false),
                         copyReceiptSpoken: copyReceiptSpoken)
                    panel?.show(takeFocus: false)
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
            switch request {
            case .pin, .selectProject, .citationLocale: break
            default: return
            }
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
        if formatMode == nil { openFormatMenu() }
        guard formatMode != nil else { return }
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
        if refocus { focusSearch() }
    }

    // MARK: Popover, Peek and focus

    func panelKeyChanged(_ key: Bool) {
        isKey = key
        if !key { announcer.cancel() }
    }

    func focusSearch(caretAtEnd: Bool = true) {
        if !citationDetailsOpen { searchField?.focus(caretAtEnd: caretAtEnd) }
    }

    func restoreSearchFocus(evenWhenFocused: Bool = false) {
        guard panel?.pickerIsOpen == true, panel?.isKeyWindow == true,
              editing == nil, !choosingLibrary, let searchField,
              evenWhenFocused || !searchField.hasFocus else { return }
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

    func selectNumber(_ number: Int, deliverNow: Bool = false) -> Bool {
        guard !inPalette else { return false }
        let numbered = navigationLayout.numberedRows
        guard numbered.indices.contains(number - 1) else { return false }
        let item = numbered[number - 1]
        if deliverNow { deliverRow(item) } else { highlight(item) }
        return true
    }

    func deliverRow(_ item: ItemRef) {
        highlight(item)
        if practicing { deliver() }
        else { queueEnter(ReturnDelivery(copyOnly: optionHeld, shown: screen?.deliveryPlan), seen: item, clicked: item) }
    }

    func openCitationDetails() {
        guard canOpenCitationDetails, let shelf = screen?.shelf else { return }
        closeFormatMenu(refocus: false)
        closeWhyFormat(refocus: false)
        closeEditing(refocus: false)
        // The references take the arrows and Delete, so the search gives up the keyboard.
        panel?.makeFirstResponder(nil)
        citationDetailsOpen = true
        if case let .edit(item, occurrence) = shelf { edit(CitationTarget(item: item, occurrence: occurrence)) }
        refreshPeek()
    }

    func closeCitationDetails() {
        guard citationDetailsOpen else { return }
        citationDetailsOpen = false
        closeEditing(refocus: false)
        refreshPeek()
        focusSearch()
    }

    /// The view captures the revision alongside the row or shelf it drew.
    func citationDrag(item: ItemRef? = nil, revision: UInt64?) -> NSItemProvider {
        guard settled, !isDelivering, !practicing, !inPalette, let state, revision == state.revision,
              state.screen.deliveryPlan.action != .sendToEditor,
              item.map({ id in rows.contains { $0.id == id } }) ?? (state.screen.preview != nil) else {
            return NSItemProvider()
        }
        let request = PickerDragRequest(item: item, revision: state.revision)
        guard let payload = try? engine.drag(request) else { return NSItemProvider() }
        return PickerCitationDrag.provider(payload)
    }

    func offersReferenceFile(_ item: ItemRef) -> Bool {
        opening != nil && !practicing && !inPalette && rowCommands(for: item).contains { $0.id == .revealPdf }
    }

    /// Use the same engine-resolved local PDF that the reader and Finder action use.
    func referenceFile(_ item: ItemRef) async throws -> URL {
        guard offersReferenceFile(item), let state else { throw CocoaError(.fileNoSuchFile) }
        let request = PickerPeekRequest(includePdf: true, item: item, revision: state.revision)
        let peek = try await engine.renderedPeek(request)
        guard let uri = peek.pdf?.uri, let file = URL(string: uri), file.isFileURL,
              FileManager.default.isReadableFile(atPath: file.path) else { throw CocoaError(.fileNoSuchFile) }
        return file
    }

    func referenceFileDrag(_ item: ItemRef) -> NSItemProvider {
        guard offersReferenceFile(item) else { return NSItemProvider() }
        let file = Task { try await referenceFile(item) }
        let provider = NSItemProvider()
        provider.registerFileRepresentation(forTypeIdentifier: UTType.pdf.identifier, fileOptions: [],
                                            visibility: .all) { completion in
            Task {
                do { completion(try await file.value, false, nil) }
                catch { completion(nil, false, error) }
            }
            return nil
        }
        provider.registerDataRepresentation(forTypeIdentifier: UTType.fileURL.identifier, visibility: .all) { completion in
            Task {
                do { completion(try await file.value.dataRepresentation, nil) }
                catch { completion(nil, error) }
            }
            return nil
        }
        return provider
    }

    func libraryReader() -> LibraryEngine { engine.libraryReader(file: file) }

    /// Where the person is in a previewed PDF; nil when the engine keeps no place.
    func rememberPdfPlace(_ request: PickerPdfPlaceRequest) async -> PickerPdfPlace? {
        try? await engine.pdfPlace(request)
    }

    /// The reader uses the same draft turn as locator editing. A delayed Return
    /// belongs only to the reference and printed page it asked the engine for.
    func usePeekPage(_ item: ItemRef, printedPage: String?, deliverNow: Bool = false) {
        guard peek == item, !inPalette, !isOpening, !isDelivering, let entry = entry(item) else { return }
        let target = entry.target
        let details = details(for: target)
        let locator = printedPage.map { Locator(term: .page, value: $0) }
        if locator != nil || details.locator?.term == .page {
            changeDetails(target, to: details.with(locator: locator), keepSearch: true)
        }
        guard deliverNow, let locator else { return }
        queueEnter(ReturnDelivery(copyOnly: optionHeld, shown: screen?.deliveryPlan), page: PickerEnterPage(item: item, locator: locator))
    }

    /// A library file opens as in the chooser. The engine reads a dropped PDF.
    func dropFile(_ file: URL) -> Bool {
        let ext = file.pathExtension.lowercased()
        if catalog?.libraryExtensions.contains(where: { $0.lowercased() == ext }) == true
            || file.hasDirectoryPath, let panel {
            panel.useLibrary(file)
            return true
        }
        return ext == "pdf" && beginLookup(.lookupPdf(path: file.standardizedFileURL.path))
    }

    var canBeginLookup: Bool { !practicing && !isDelivering && !choosingLibrary && !isCapturingScreen }

    @discardableResult
    func beginLookup(_ intent: PickerIntent) -> Bool {
        guard canBeginLookup else { return false }
        closeFormatMenu(refocus: false)
        if opening == nil || isOpening {
            pendingLookup = intent
        } else {
            send(intent)
        }
        return true
    }

    /// ⌘L: the page and details of the reference Return would cite last.
    func edit(_ item: ItemRef? = nil) {
        let entry = if let item { self.entry(item) } else { citation.last }
        if let entry { edit(entry.target) }
    }

    func edit(_ target: CitationTarget) {
        guard let entry = entry(target) else { return }
        if let editingTarget, self.entry(editingTarget)?.target == entry.target, citation.count > 1 {
            closeEditing(refocus: false)
            return
        }
        closeWhyFormat(refocus: false)
        closeFormatMenu(refocus: false)
        setPeek(nil)
        citationDetailsOpen = true
        promotedEditingOccurrence = nil
        editingTarget = target
        formExamples = []
        examples(for: target)
        DispatchQueue.main.async { [weak self] in self?.locatorField?.focus(caretAtEnd: true) }
    }

    func closeEditing(refocus: Bool = true) {
        guard editingTarget != nil else { return }
        editingTarget = nil
        promotedEditingOccurrence = nil
        formsTask?.cancel()
        formExamples = []
        refreshPeek()
        // One reference's details close with its fields; a list stays open for the next.
        if refocus {
            if citationDetailsOpen { if citation.count <= 1 { closeCitationDetails() } }
            else { focusSearch() }
        }
    }

    func togglePeek(_ item: ItemRef? = nil) {
        let reference = queuedHighlight ?? screen?.peekTarget?.id
        guard !practicing, let item = item ?? reference else { return }
        if state?.palette == nil, item != reference {
            peekOverride = true
            highlight(item)
        } else {
            peekOverride = !(peekOverride ?? previewPanel)
        }
        refreshPeek()
    }

    /// The engine resolved the printed page to a file page. Keep it until the
    /// matching reader is ready, even when Peek is still loading the PDF.
    func openPeek(_ url: URL, page: UInt64, item: ItemRef?) {
        if let item, item != screen?.peekTarget?.id { highlight(item) }
        let target = item ?? screen?.peekTarget?.id
        if peek != target { setPeek(nil) }
        peekOverride = true
        peekDestination = (url, page, target)
        refreshPeek()
        if settled, (peekRow == nil || (renderedPeek != nil && renderedPeek?.pdf?.uri != url.absoluteString)) {
            finishPeek(.external)
        }
    }

    func navigatePeek(in reader: PeekPDFReader?) {
        guard let destination = peekDestination, destination.item == peekRow?.id, settled else { return }
        guard let reader, reader.source.uri == destination.url.absoluteString else { finishPeek(.external); return }
        finishPeek(reader.openPage(destination.page) ? .opened : .unavailable)
    }

    private enum PeekOutcome { case opened, unavailable, external, cancelled }

    private func finishPeek(_ outcome: PeekOutcome) {
        guard let destination = peekDestination.take() else { return }
        switch outcome {
        case .opened:
            if case .pageUnavailable = failure { failure = nil }
        case .unavailable: failure = .pageUnavailable(destination.page)
        case .external:
            // The attachment the person can open may be outside Ibis's reading folders.
            peekOverride = false
            setPeek(nil)
            if !openExternal(destination.url) { reportFailedAction() }
        case .cancelled: break
        }
    }

    private func setPeek(_ item: ItemRef?) {
        if peek != item {
            if let destination = peekDestination, destination.item != item {
                finishPeek(.cancelled)
            }
            peek = item
            renderedPeek = nil
            peekTask?.cancel()
            peekRequest = nil
        }
    }

    private func refreshPeek() {
        guard opening != nil, !practicing, !isOpening, !formatMenuOpen, !citationDetailsOpen,
              peekOverride ?? previewPanel else {
            finishPeek(.cancelled)
            setPeek(nil)
            return
        }
        let target = screen?.peekTarget?.id
        if let destination = peekDestination, target == nil || destination.item != target {
            guard settled else { return }
            finishPeek(.cancelled)
        }
        setPeek(target)
        if peekRequest?.revision != state?.revision {
            renderedPeek = nil
            peekTask?.cancel()
            peekRequest = nil
        }
        guard settled, let item = peekRow?.id, let revision = state?.revision else { return }
        let request = PickerPeekRequest(includePdf: needsLegacyPeekPDF, item: item, revision: revision)
        guard request != peekRequest else { return }
        peekTask?.cancel()
        peekRequest = request
        peekTask = Task { [weak self, engine] in
            let preview = try? await engine.renderedPeek(request)
            guard !Task.isCancelled, let self, peekRequest == request else { return }
            guard settled, state?.revision == request.revision, screen?.peekTarget?.id == request.item else {
                peekRequest = nil
                return
            }
            if let destination = peekDestination, preview?.pdf?.uri != destination.url.absoluteString {
                finishPeek(.external)
                return
            }
            if preview == nil { peekRequest = nil }
            renderedPeek = preview
        }
    }

    private func examples(for target: CitationTarget) {
        formsTask?.cancel()
        guard let preview = state?.screen.preview, !preview.ticket.isEmpty,
              let entry = entry(target), let index = citation.firstIndex(where: { $0.target == entry.target }) else { return }
        let request = PickerFormsRequest(contentHash: preview.contentHash, item: UInt64(index), ticket: preview.ticket)
        formsTask = Task {
            guard let reply = try? await engine.forms(request), !Task.isCancelled else { return }
            formExamples = reply.forms
        }
    }
}

struct CitationTarget: Hashable {
    let item: ItemRef
    let occurrence: UInt64?
}

extension PickerEntry {
    var target: CitationTarget { CitationTarget(item: row.id, occurrence: occurrence) }
}

private extension PickerIntent {
    var opensPalette: Bool { if case .openPalette = self { true } else { false } }

    var isAddition: Bool {
        switch self {
        case .lookupPdf, .lookupText, .lookupBibtex, .confirmLookup, .cancelLookupPreview, .dismissOnlineResult,
             .online(.enableOnlineLookup), .online(.addLookupBibtex), .online(.addLookupZotero), .online(.undoLookup):
            true
        default: false
        }
    }

    var isNoticeFeedback: Bool {
        switch self {
        case .noticeContext, .noticeFeedback, .presentation, .inputUsed, .refreshNotice, .noticeInteraction: true
        default: false
        }
    }

    var isSurface: Bool {
        switch self {
        case .setKeepOpen, .toggleLargerPicker, .clearDraft: true
        default: false
        }
    }

    var canChangeDraft: Bool {
        switch self {
        case .add, .toggle, .toggleHighlighted, .remove, .repeat, .reorder, .undo, .redo, .details,
             .useFormat, .reopenLast, .runPalette, .clearDraft: true
        default: false
        }
    }

    var detailsTarget: CitationTarget? {
        if case let .details(_, item, _, occurrence) = self { return CitationTarget(item: item, occurrence: occurrence) }
        return nil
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
    (error as? LinkError)?.errorDescription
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
