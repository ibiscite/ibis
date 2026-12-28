import AppKit
import CIbisNative
import Combine
import SwiftUI
import Synchronization
import UniformTypeIdentifiers

extension PickerRow {
    var isReference: Bool { command == nil && citation == nil }
}

/// The picker's one store. The engine's session owns the citation: the
/// results, the highlighted row, the references added and what Return
/// delivers arrive in `state`. The store keeps only what is
/// the shell's own: the field's text, the window, Peek, the details popover,
/// focus and the keys.
@MainActor
final class PickerStore: ObservableObject {
    /// Where controls sit, so menus open at them; the glyph and the first
    /// row's icon and title let review shots check the grid.
    enum Anchor: Hashable {
        case format, formatDisclosure, citation, actions, glyph, query, rowIcon, rowTitle, selectedRow, results, status
        case delivery, systemButton, additionSave, searchChrome, footerChrome, emptyBody, resultsContent, flagMark, documentCheck
        case referenceRow(ItemRef), noticeAction(PickerCommand), trailingRowAction
        case citationQuote, citationText, citationDisclosure, referenceTitle(ItemRef), referenceActions(ItemRef)
        case recoveryAction(String)
        case addedMark(ItemRef), systemSelection, sidebarIcon(String)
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
    private(set) var practiceDestination: String?
    private var practiceWords: String?
    var practiceChooseLibrary: (() -> Void)?
    var practiceProgress: ((PracticeProgress) -> Void)?
    var practiceCompleted: ((String, [CitationItem]) -> Void)?
    @Published private(set) var isOpening = false
    var isReloading: Bool { isOpening && opening?.reload == true }
    /// The opening's library is still being read: its loading card shows until it is.
    @Published private(set) var libraryLoading = false
    @Published private(set) var isDelivering = false
    /// The app takes the citation itself and is slow to: what the picker waits for.
    @Published private(set) var waitingFor: String?
    @Published private(set) var isChangingFormat = false
    private enum Failure {
        case operation(Error)
        case libraryChoice(LibrarySources)
        case words(String)
        case action
        case screenRecording(offersCopiedScreenshot: Bool)
        /// Settings opened for Screen Recording; macOS may need Ibis restarted.
        case screenRecordingRestart

        @MainActor var text: String? {
            switch self {
            case .operation(let error): pickerError(error)
            case .libraryChoice(let libraries): libraries.replacementProblem
            case let .words(text): text
            case .action: PickerWords.text(.requestFailed)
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
    private var shownSearchHint: UInt64?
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
    @Published private var citationDraft: PickerDetails?
    private var kindBeforeDraft: LocatorTerm?
    var editingInPopover: Bool { citationDraft != nil }
    var focusedReference: CitationTarget?
    /// Only its page is being typed, in a small popover on the citation, with the results still there.
    var addingPage: Bool { editingTarget != nil && !citationDetailsOpen && !editingInPopover }

    var focusedEdit: PickerEditTarget? {
        guard citationDetailsOpen, let focus = editingTarget ?? focusedReference else { return nil }
        return entry(focus)?.editTarget
    }
    private var promotedEditingOccurrence: UInt64?
    var editing: ItemRef? { editingTarget?.item }
    @Published var savedHighlights: PickerHighlights?
    @Published var reading: PickerReading?
    @Published private(set) var explainingFormat: FormatExplanation?
    private var explanationTask: Task<Void, Never>?
    @Published private(set) var peek: ItemRef?
    @Published private(set) var renderedPeek: PickerPeek?
    private var previewPanel = false
    var openExternal: (URL) -> Bool = { NSWorkspace.shared.open($0) }
    private var peekOverride: Bool?
    private var peekRequest: PickerPeekRequest?
    private var peekTask: Task<Void, Never>?
    @Published private(set) var numbers = false
    @Published private var resultsOffset: CGFloat = 0
    @Published private(set) var isKey = false
    /// The search's selection is one Ibis made, so typing replaces it.
    var searchSelectionIsSeeded = false
    @Published private(set) var pasteDecision: IbisDelivery?
    /// Requests a scroll when keyboard navigation or a resumed draft needs to reveal a row.
    @Published private(set) var revealRequest: CGFloat?
    @Published var appearance: Appearance = .system
    @Published var density: Density = .medium
    @Published var doubleClickSends = true
    @Published var showItemType = true
    @Published var searchIcon: SearchIcon = .bird
    @Published var pickerSize: PickerSize = .standard
    /// Where the next opening sits on a display without a remembered move.
    var pickerPlacement: OpeningPlacement = .sentence
    @Published var accent: Accent = .system
    @Published var textSize: TextSize = .default
    @Published var homeShortcuts: [HomeShortcut] = []
    var smallSurprises = false
    @Published var formatMode: PickerFormatMode? { didSet { refreshPeek() } }
    @Published var formatQuery = ""
    var formatMenuOpen: Bool { formatMode != nil }
    @Published var keyboardHelpOpen = false
    var keepOpen: Bool {
        get { screen?.keepOpen == true }
        set { send(.setKeepOpen(on: newValue)) }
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
    @Published private(set) var heightLimit = LayoutTokens.pickerFrame(.standard).height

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
    private(set) var canSuggestManuscript = false
    weak var panel: PickerPanel?
    weak var searchField: NSTextField?
    weak var locatorField: NSTextField?
    weak var locatorMenu: NSPopUpButton?
    weak var prefixField: NSTextField?
    weak var suffixField: NSTextField?
    weak var formMenu: NSPopUpButton?
    /// A paste was copied instead for want of access; the app asks once.
    var needsPasteAccess: (() -> Void)?
    /// A citation reached the app: the menu bar item nods.
    var didDeliver: (() -> Void)?
    var birdLooksUp: (() -> Void)?
    /// Only the engine's announcement leaves the picker. Clipboard content stays private.
    var didReceiveDelivery: ((String, DeliveryEffect) -> Void)?
    private(set) var copyConfirmation: String?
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

    var previewClient: PreviewClient { PreviewClient(engine: engine) }

    var previewConnection: () -> Bool {
        { [weak self, openingGeneration] in self?.openingGeneration == openingGeneration && self?.opening != nil }
    }

    /// Shows the citation a PDF added, then presses Return when the person cited rather than added.
    func refreshAfterPreviewCitation(next step: PreviewWireNext) {
        guard let opening else { return }
        Task { [weak self, engine, openingGeneration] in
            guard let next = try? await engine.readFormat(for: opening),
                  let self, self.openingGeneration == openingGeneration, self.opening == opening else { return }
            self.apply(next)
            if step == .deliver { self.deliver() }
        }
    }
    private let openPicker: (PickerOpenRequest) async throws -> PickerOpenResult
    private let libraryChange: (UInt64) async throws -> PickerOpenResult
    private let loginOffer: LoginOffer?
    private typealias RowCopy = (current: () -> Bool, write: (PickerDragResult) -> Bool)
    var beginRowCopy: () -> (PickerDragResult) -> Bool = {
        let token = ibis_native_begin(false)
        return { content in
            let receipt = PickerStore.write(token, content.text, content.html, content.rtf, paste: false, giveBack: false)
            return ibis_native_copy_current(receipt)
        }
    }
    private let copyCurrent: @MainActor @Sendable (UInt32) -> Bool
    private let beginCitationWrite: () -> ((PickerDeliverResult) -> UInt32)?
    private let acknowledgeNoticeShown: (PickerIntent) async throws -> Void
    private let now: () -> Date
    private lazy var practiceEngine = engine.separateConnection()
    private var discoveredZotero: ZoteroPresence?
    private var hasPreviousZotero = false
    private var highlightHidden = false
    private let nativePasteDecision: (Int32, Bool) -> IbisDelivery
    private(set) var openingGeneration: UInt64 = 0
    private var opening: PickerOpenRequest?
    private var openedOnlyForPractice = false
    private var openingTask: Task<Void, Never>?
    private(set) var dismissal: Task<Void, Never>?
    private var pendingDismissals = 0
    private var pendingLookup: PickerIntent?
    private var hiddenDraft = HiddenDraft.empty
    private var outbox: [(intent: PickerIntent, typed: UInt64, searchStarted: ContinuousClock.Instant?, copy: RowCopy?)] = []
    private var pump: Task<Void, Never>?
    private var inFlight: PickerIntent?
    /// Return while the picker opens, or in the practice.
    private var pendingReturn: (query: String, variant: DeliveryVariant, copy: Bool, runAction: Bool)?
    /// A press keeps its mark until the person leaves or cancels.
    private nonisolated let deliveryMarks = Atomic<UInt64>(0)
    private nonisolated var deliveryMark: UInt64 { deliveryMarks.load(ordering: .acquiring) }
    private var inputs: UInt64 = 0
    private var lastTyped: UInt64 = 0
    private var answered: PickerDelivery?
    private var pressStarted: ContinuousClock.Instant?
    /// Each reference's details as last sent, until that intent's own reply
    /// arrives, so an older reply never overwrites what is being typed.
    private var sentDetails: [CitationTarget: PickerDetails] = [:]
    /// A locator kind chosen while the value is still blank: nothing is sent yet, but the field shows it.
    @Published private var chosenKind: [CitationTarget: LocatorTerm] = [:]
    private(set) var deliveryTask: Task<Void, Never>?
    private var searchAfterReturn = false
    private(set) var writingCitation = false
    private var targetName: String?
    private var targetPID: Int32?
    private(set) var wordDestination: AccessibilityWindow.WordDestination?
    private var pasteTargetChanged = false
    private var selectionSearch: String?
    private var openingClue: PickerIntent?

    func suggestClipboard() {
        guard libraryReady, query.isEmpty, !practicing, editorRequest == nil else { return }
        let clipboard = NSPasteboard.general
        let change = clipboard.changeCount
        let files = clipboard.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true])
            as? [URL] ?? []
        let text = files.isEmpty
            ? clipboard.string(forType: .string) ?? clipboard.string(forType: .URL) ?? ""
            : files.count == 1 ? files[0].path : ""
        guard clipboard.changeCount == change else { return }
        highlightHidden = false
        send(.suggest(source: .clipboard, text: text.utf8.count <= 2048 ? text : ""))
    }
    private var editedDuringOpen = false
    /// Another library was chosen and is being checked. What is typed meanwhile is a search in it.
    var libraryComing = false {
        didSet { if libraryComing { editedDuringOpen = false } }
    }
    /// The app's selection on its way into the search, and whether typing or a kept search came first.
    /// Ibis pastes only over text the person saw.
    private var selectionIsComing = false
    private var selectionStayedHidden = false
    private let announcer = PickerAnnouncer()
    private static let appRun = UUID().uuidString.replacingOccurrences(of: "-", with: "").lowercased()
    private var formsTask: Task<Void, Never>?
    private var noticeExpiry: Task<Void, Never>?

    init(engine: EngineClient, file: URL? = nil, loginOffer: LoginOffer? = nil,
         openPicker: ((PickerOpenRequest) async throws -> PickerOpenResult)? = nil,
         libraryChange: ((UInt64) async throws -> PickerOpenResult)? = nil,
         writeCitation: ((PickerDeliverResult) -> UInt32)? = nil,
         copyCurrent: (@MainActor @Sendable (UInt32) -> Bool)? = nil,
         acknowledgeNoticeShown: ((PickerIntent) async throws -> Void)? = nil,
         now: @escaping () -> Date = Date.init,
         nativePasteDecision: @escaping (Int32, Bool) -> IbisDelivery = ibis_native_paste_decision) {
        self.engine = engine
        self.openPicker = openPicker ?? engine.open
        self.libraryChange = libraryChange ?? { try await engine.libraryChange(revision: $0) }
        self.loginOffer = loginOffer
        if let writeCitation {
            self.beginCitationWrite = { writeCitation }
            self.copyCurrent = copyCurrent ?? { _ in true }
        } else {
            self.beginCitationWrite = Self.beginNativeCitationWrite
            self.copyCurrent = { ibis_native_copy_current($0) }
        }
        self.acknowledgeNoticeShown = acknowledgeNoticeShown ?? { _ = try await engine.act($0) }
        self.now = now
        self.file = file
        self.nativePasteDecision = nativePasteDecision
        changeTask = Task { [weak self, engine] in
            for await change in engine.pickerChanges.stream {
                guard let self else { return }
                if case .picker(let state) = change.event {
                    self.pushed = state
                    self.applyPushed()
                } else {
                    self.suggestionChange = change
                }
            }
        }
    }

    deinit { changeTask?.cancel() }

    // MARK: What the views read

    var sections: [PickerSection] { state?.screen.sections ?? [] }
    var inPalette: Bool { state?.palette != nil }
    var rows: [PickerRow] { sections.flatMap(\.rows) }
    var references: [PickerRow] { rows.filter(\.isReference) }
    var highlight: ItemRef? { state?.highlight }
    private var queuedHighlight: ItemRef? {
        for case let (.highlight(item), _, _, _) in outbox.reversed() { return item }
        if case let .highlight(item)? = inFlight { return item }
        return nil
    }
    private var peekTarget: PickerRow? {
        guard let target = screen?.peekTarget, target.isReference else { return nil }
        return target
    }
    var peekRow: PickerRow? {
        guard let target = peekTarget, target.id == peek else { return nil }
        return target
    }
    @Published private var suggestionChange: Change?
    private var changeTask: Task<Void, Never>?
    /// The citation the engine sent after the rows, until the reply it follows is drawn.
    private var pushed: PickerState?

    var highlightCard: PickerSuggestion? {
        guard !highlightHidden, !isOpening else { return nil }
        if let change = suggestionChange, change.revision == state?.revision,
           case .suggestion(let suggestion) = change.event { return suggestion }
        return state?.suggestion
    }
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
        return pendingReturn != nil || answered != nil || outbox.contains { $0.intent.press == deliveryMark } || inFlight?.press == deliveryMark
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
        return citation.first { $0.row.id == target.item && $0.occurrence == occurrence }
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
        return screen?.deliveryPlan.title ?? ""
    }

    var deliveryShortTitle: String {
        action(.deliver)?.shortLabel ?? ""
    }

    var deliveryKey: String? { key(for: .deliver)?.glyph }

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
    func refuse(_ text: String) { failure = .words(text) }
    func reportFailedAction() { failure = .action }

    @discardableResult
    func copyText(_ text: String) -> Bool {
        guard withUtf8(text, { ibis_native_copy_text($0) }) else { return false }
        if let copyConfirmation { NoticeHUD.announce(copyConfirmation) }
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
        if let waitingFor { return waitingFor }
        if readingScreen { return PickerWords.text(.readingScreenText) }
        return copiedScreenshot ? PickerWords.text(.copiedScreenshot) : state?.readsAs
    }
    var searchHint: PickerSearchHint? {
        guard query.isEmpty, readsAs == nil, !hasNotice, !isOpening, !keyboardHelpOpen,
              !formatMenuOpen, !citationDetailsOpen, citationVerification == nil else { return nil }
        return screen?.emptySearchHint
    }
    var listNote: String? { readsAs ?? searchHint?.text }
    var headerNote: String? {
        guard showsList else { return listNote }
        // The placeholder's help belongs above command rows without a result heading.
        if rows.first(where: { $0.id == highlight })?.command == .leavePlaceholder,
           resultSections.first?.heading != true || resultSections.first?.title != nil { return readsAs }
        guard let searchHint else { return nil }
        // Some lists have no heading or use the heading for their own words.
        if screen?.empty == nil, let first = resultSections.first, first.heading == true, first.title == nil { return nil }
        return searchHint.text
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

    func searchHintShown() {
        guard opening != nil, panel?.isVisible == true, let searchHint else { return }
        shownSearchHint = searchHint.opening
    }

    // The keys may have given way to another notice before the picker closes.
    private func takeShownNotices() -> [PickerIntent] {
        var shown: [PickerIntent] = []
        if let shownSearchHint {
            shown.append(.noticeFeedback(feedback: .shown, opening: shownSearchHint, prompt: .firstKeysTip))
        }
        if let (opening, prompt) = shownPrompt {
            shown.append(.noticeFeedback(feedback: .shown, opening: opening, prompt: prompt))
        }
        shownSearchHint = nil
        shownPrompt = nil
        return shown
    }

    private func acknowledgeShownNoticeAfterDelivery() {
        let shown = takeShownNotices()
        guard !shown.isEmpty else { return }
        let previous = dismissal
        dismissal = Task { [acknowledgeNoticeShown] in
            await previous?.value
            for intent in shown { try? await acknowledgeNoticeShown(intent) }
        }
    }

    func actOnNotice(_ notice: PickerNotice) {
        defer { restoreSearchFocus() }
        switch notice.action {
        case .fix:
            if let status = notice.status {
                runFix(status.fix, target: status.item.map { CitationTarget(item: $0, occurrence: status.occurrence) })
            }
        case .undo: send(.undo)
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
            else if notice.command == .saveCitationKeys { saveCitationKeys() }
            else if let command = notice.command,
                    [.lookupOnline, .enableOnlineLookup, .retractionCheck, .findFreeCopy, .deadLinkCheck, .archiveLink, .saveArchiveLink,
                     .addLookupBibtex, .addLookupZotero, .undoLookup].contains(command) {
                send(action(command)?.intent ?? .online(command: command, sends: nil))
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
    func completeScope(_ query: String) {
        guard let state, let index = scopeSuggestions.firstIndex(where: { $0.query == query }) else { return }
        send(.completeScope(index: UInt64(index), shown: state.revision))
        focusSearch()
    }

    /// The highlighted search result, when the last online check flagged it.
    var flaggedRow: PickerRow? {
        guard !query.isEmpty, !inPalette, !practicing, let highlight else { return nil }
        return references.first { $0.id == highlight && $0.flag != nil }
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

    /// The least the list shows. Past that, the enclosing scroll view reveals the footer.
    var firstRowHeight: CGFloat { rows.first.flatMap { measurements.rows[$0.id] }?.maxY ?? 1 }

    var resultsLayout: PickerResultsLayout { currentLayout() }

    /// A second arrow can arrive before SwiftUI draws the preceding reveal.
    var navigationLayout: PickerResultsLayout { currentLayout(offset: revealRequest) }

    private func currentLayout(offset: CGFloat? = nil) -> PickerResultsLayout {
        PickerResultsLayout(order: rows.map(\.id), commands: Set(rows.filter { $0.command != nil }.map(\.id)), rows: measurements.rows,
                            contentHeight: measurements.bodyHeight, viewport: measurements.list,
                            offset: offset ?? resultsOffset)
    }

    // MARK: Opening and closing

    func place(_ request: PickerPlaceRequest) async -> PickerPlace? {
        try? await engine.requestPickerPlace(request)
    }

    func capturePolicy(_ request: PickerCapturePolicyRequest) async -> PasteChoice? {
        await dismissal?.value
        return try? await engine.requestPickerCapturePolicy(request)
    }

    /// Opens for the app in front. `capture` reads its site and, once, the
    /// short text selected there, which becomes the search (K5).
    func present(app: String?, name: String? = nil, pid: Int32? = nil, identity: String? = nil,
                 historyDocument: PickerHistoryDocument? = nil, foregroundDocument: String? = nil, writerToken: String? = nil,
                 wordDestination: AccessibilityWindow.WordDestination? = nil,
                 capture: () -> (site: String?, selection: String?, clue: PickerIntent?) = { (nil, nil, nil) }) {
        dismiss()
        let (site, selection, clue) = capture()
        openingClue = clue
        if let loginOffer {
            availableNoticeOffers = loginOffer.canRegister() ? [.openAtLogin] : []
            completedNoticeDeliveries = nil
        }
        selectionSearch = selection
        query = ""
        state = nil
        failure = nil
        targetName = name
        targetPID = pid
        self.wordDestination = wordDestination
        pasteTargetChanged = false
        pasteDecision = nil
        open(PickerOpenRequest(app: app, appRun: Self.appRun, editor: nil, file: file?.path, historyDocument: historyDocument, identity: identity, language: PickerWords.language,
                               presentation: initialPresentation(foregroundDocument: selection == nil && clue == nil ? foregroundDocument : nil),
                               reload: nil, resume: true, rowsFirst: true, site: site, summoned: true, writerToken: writerToken))
    }

    var editorRequest: String? { opening?.editor }

    func presentForEditor(_ request: String) {
        dismiss()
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
                               reload: nil, resume: false, rowsFirst: true, site: nil, summoned: true, writerToken: nil))
    }

    func reload() {
        guard let opening else { return }
        open(PickerOpenRequest(app: opening.app, appRun: opening.appRun, editor: opening.editor, file: file?.path,
                               historyDocument: opening.historyDocument, identity: opening.identity, language: opening.language,
                               presentation: opening.editor == nil ? initialPresentation() : nil,
                               reload: true, resume: true, rowsFirst: opening.rowsFirst, site: opening.site, summoned: false, writerToken: opening.writerToken))
        reconcileKeyboardFocus()
    }

    func useSavedLibrary() {
        let typed = libraryComing && editedDuringOpen
        libraryComing = false
        endPractice()
        file = nil
        failure = nil
        guard let opening else { return }
        catalog = nil
        state = nil
        open(PickerOpenRequest(app: opening.app, appRun: opening.appRun, editor: opening.editor, file: nil,
                               historyDocument: opening.historyDocument, identity: opening.identity, language: opening.language,
                               presentation: opening.editor == nil ? initialPresentation() : nil,
                               reload: nil, resume: true, rowsFirst: opening.rowsFirst, site: opening.site, summoned: false, writerToken: opening.writerToken))
        editedDuringOpen = typed
    }

    func reportLibraryChoice(_ libraries: LibrarySources) { failure = .libraryChoice(libraries) }

    private func open(_ request: PickerOpenRequest) {
        suggestionChange = nil
        closeWhyFormat(refocus: false)
        setPeek(nil)
        announcer.cancel()
        retireReturn()
        opening = request
        openedOnlyForPractice = false
        openingTask?.cancel()
        let dismissal = dismissal
        let previousDelivery = deliveryTask
        isOpening = true
        libraryLoading = false
        // Text typed while the library opens is the person's and must survive the reply.
        editedDuringOpen = false
        selectionIsComing = false
        selectionStayedHidden = false
        highlightHidden = false
        openingTask = Task {
            do {
                // The next opening must follow the old window's last intents and dismissal.
                await dismissal?.value
                await previousDelivery?.value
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
                let sources = opened.firstRun && ReviewState.requested == nil
                    ? try? await engine.discoverZotero() : nil
                try Task.checkCancellation()
                discoveredZotero = sources?.zoteroPresence
                hasPreviousZotero = sources?.previousNightlyZotero != nil
                let selection = selectionSearch.take()
                let clue = openingClue.take()
                let resumed = opened.state.resumed != nil
                refreshPasteDecision(updateNotice: false, pasteEnabled: opened.pasteEnabled)
                let context = presentation()
                let presented = try await engine.act(.presentation(presentation: context))
                try Task.checkCancellation()
                let typed = editedDuringOpen ? query : nil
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
                if opened.state.querySet, typed == nil {
                    query = opened.state.query
                    searchSelectionIsSeeded = opened.state.querySelected
                }
                announce(opened.state)
                apply(presented)
                let updated = presentation()
                if context.copy != updated.copy { send(.presentation(presentation: updated)) }
                shownPrompt = nil
                if request.summoned == true { shownSearchHint = nil }
                updateNoticeContext()
                if resumed { revealHighlight() }
                let pending = pendingReturn.take()
                if let wordDestination { engine.readAhead(wordDestination) }
                if let intent = pendingLookup.take() {
                    send(intent)
                } else {
                    // In the order they happened: what was selected, then what was typed.
                    if let selection { selectionIsComing = true; send(.selected(text: selection)) }
                    else if let clue { send(clue) }
                    if let typed { send(.type(query: typed)) }
                    if let pending, pending.query == query {
                        // Pressed before anything showed, so it delivers only what the engine is sure of.
                        send(.enter(clicked: nil, copy: pending.copy, page: nil, press: deliveryMark, runAction: pending.runAction, seen: nil,
                                    shown: nil, variant: pending.variant))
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
                    take(completed.state)
                    if pump == nil { deliverAnswer() }
                }
            } catch {
                guard !Task.isCancelled else { return }
                isOpening = false
                libraryLoading = false
                pendingReturn = nil
                if let editor = request.editor, editorRequest == editor {
                    panel?.editorRequestEnded(editor)
                    return
                }
                failure = .operation(error)
            }
        }
    }

    /// The person closed the reading view, so the engine can forget its words.
    func closeReading() {
        guard reading != nil else { return }
        reading = nil
        send(.closeReading)
    }

    func dismiss(forDelivery: Bool = false) {
        savedHighlights = nil
        if forDelivery, reading != nil {
            // Delivery skips Dismiss. Finish forgetting this view before the next opening.
            let previous = dismissal
            let pending = pump
            dismissal = Task { [engine] in
                await previous?.value
                await pending?.value
                _ = try? await engine.act(.closeReading)
            }
        }
        reading = nil
        openDocument = nil
        announcer.cancel()
        cancelScreenSearch(dismissing: panel)
        copiedScreenshot = false
        openingGeneration &+= 1
        let wasOpen = opening != nil && !openedOnlyForPractice
        let wasEditor = editorRequest != nil
        endPractice()
        selectionSearch = nil
        openingClue = nil
        pendingLookup = nil
        opening = nil
        openedOnlyForPractice = false
        highlightHidden = true
        if state?.suggestion != nil { state = catalog?.state }
        openingTask?.cancel()
        libraryLoading = false
        if wasOpen { hiddenDraft = wasEditor ? .empty : .unconfirmed }
        if !forDelivery { wordDestination?.stopReading() }
        if wasOpen && !forDelivery {
            let previousDismissal = dismissal
            let openingTask = openingTask
            let pendingIntents = pump
            let shown = takeShownNotices()
            pendingDismissals += 1
            dismissal = Task { [weak self, engine, acknowledgeNoticeShown] in
                await previousDismissal?.value
                await openingTask?.value
                await pendingIntents?.value
                for intent in shown { try? await acknowledgeNoticeShown(intent) }
                let final = try? await engine.act(.dismiss)
                guard let self else { return }
                self.pendingDismissals -= 1
                if wasEditor { return }
                guard let final else {
                    self.hiddenDraft = .unconfirmed
                    return
                }
                self.hiddenDraft = final.keptSeconds.map { .retained(until: self.now().addingTimeInterval(TimeInterval($0))) } ?? .empty
            }
        }
        sentDetails = [:]
        chosenKind = [:]
        isChangingFormat = false
        closeEditing(refocus: false)
        closeWhyFormat(refocus: false)
        peekOverride = nil
        setPeek(nil)
        showNumbers(false)
        resetResultsScroll()
        noticeExpiry?.cancel()
        noticeExpiry = nil
        formatMode = nil
        keyboardHelpOpen = false
        citationDetailsOpen = false
        searchAfterReturn = false
        if !forDelivery {
            retireReturn()
            if !writingCitation { ibis_native_cancel() }
        }
    }

    func applySettings(_ settings: SettingsResult) {
        historyEnabled = settings.preferences.recentCitations
        canSuggestManuscript = settings.canSuggestManuscript
        smallSurprises = settings.preferences.smallSurprises
        copyConfirmation = settings.copyConfirmation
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
        homeShortcuts = settings.homeShortcuts
        if previewPanel != settings.preferences.previewPanel {
            previewPanel = settings.preferences.previewPanel
            peekOverride = nil
            refreshPeek()
        }
    }

    private func presentation(foregroundDocument: String? = nil) -> PickerPresentation {
        let proof = pinnedDestination?.decision ?? pasteDecision
        return PickerPresentation(copy: proof?.copyReason, foregroundDocument: foregroundDocument, hasPreviousZotero: hasPreviousZotero,
                                  pasteReady: proof == IbisPasted,
                                  targetName: pinnedDestination?.name ?? targetName, wordPane: nil,
                                  zoteroPresence: discoveredZotero)
    }

    private func initialPresentation(foregroundDocument: String? = nil) -> PickerPresentation {
        // The engine applies saved consent to the native capability.
        refreshPasteDecision(updateNotice: false, pasteEnabled: true)
        return presentation(foregroundDocument: foregroundDocument)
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

    /// `words` is what the introduction asks for at this step.
    func presentPractice(_ words: String? = nil, output: String? = nil, destination: String? = nil) {
        dismiss()
        practiceDestination = destination
        practiceWords = words?.lowercased()
        catalog = nil
        targetName = nil
        targetPID = nil
        wordDestination = nil
        pasteTargetChanged = false
        pasteDecision = nil
        opening = PickerOpenRequest(app: nil, appRun: nil, editor: nil, file: nil, historyDocument: nil, identity: nil, language: PickerWords.language,
                                    presentation: nil, reload: nil, resume: false, rowsFirst: true, site: nil, summoned: nil, writerToken: nil)
        openedOnlyForPractice = true
        beginPractice(words, output: output)
    }

    func startReviewPractice() {
        guard ReviewState.requested == .practice, screen?.empty?.kind == .newLibrary else { return }
        beginPractice()
    }

    private func beginPractice(_ words: String? = nil, output: String? = nil) {
        guard let opening else { return }
        practicing = true
        query = ""
        state = nil
        pendingReturn = nil
        failure = nil
        isOpening = true
        let closing = dismissal
        openingTask = Task {
            do {
                await closing?.value
                try Task.checkCancellation()
                let reply = try await practiceEngine.openPractice(opening.language, words: words, output: output)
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
        practiceDestination = nil
        practiceWords = nil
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

    var documentCheckLabel: String? {
        guard query.isEmpty, searchVisible, !inPalette, !practicing, !isOpening, editorRequest == nil,
              !formatMenuOpen, !citationDetailsOpen, screen?.addition == nil,
              let formats = catalog?.documentExtensions, !formats.isEmpty else { return nil }
        if let file = openDocument, formats.contains(file.pathExtension.lowercased()) {
            return PickerWords.text(.checkDocument, file.lastPathComponent)
        }
        return PickerWords.text(.checkDocumentAction)
    }

    func checkPickerDocument(shown: URL?) {
        guard documentCheckLabel != nil, shown == openDocument, canBeginLookup, let panel,
              let formats = catalog?.documentExtensions else { return }
        if let file = shown, formats.contains(file.pathExtension.lowercased()) {
            panel.checkDocument?(file)
            return
        }

        let chooser = NSOpenPanel()
        chooser.prompt = PickerWords.text(.checkDocumentAction)
        chooser.allowedContentTypes = formats.compactMap { UTType(filenameExtension: $0, conformingTo: .data) }
        let generation = openingGeneration
        choosingLibrary = true
        chooser.beginSheetModal(for: panel) { [weak self] response in
            guard let self else { return }
            choosingLibrary = false
            guard openingGeneration == generation, panel.isVisible else { return }
            guard response == .OK, let url = chooser.url, documentCheckLabel != nil,
                  formats.contains(url.pathExtension.lowercased()) else {
                restoreSearchFocus()
                return
            }
            panel.checkDocument?(url)
        }
    }

    func chooseManuscript() {
        guard !choosingLibrary, let panel, let catalog else { return }
        let chooser = NSOpenPanel()
        chooser.allowedContentTypes = catalog.manuscriptExtensions.compactMap { UTType(filenameExtension: $0, conformingTo: .data) }
        chooser.message = title(.chooseManuscript)
        if let openDocument, openDocument.isFileURL,
           catalog.manuscriptExtensions.contains(openDocument.pathExtension.lowercased()) {
            chooser.nameFieldStringValue = openDocument.lastPathComponent
        }
        let generation = openingGeneration
        choosingLibrary = true
        chooser.beginSheetModal(for: panel) { [weak self] response in
            guard let self else { return }
            choosingLibrary = false
            guard openingGeneration == generation else { return }
            if response == .OK, let url = chooser.url {
                highlightHidden = false
                send(.suggestDocument(path: url.path))
            }
            restoreSearchFocus()
        }
    }

    func choosePickerLibrary(locate: Bool = false) {
        guard !choosingLibrary else { return }
        guard practicing else {
            panel?.chooseLibrary(locate: locate)
            return
        }

        if openedOnlyForPractice, let practiceChooseLibrary {
            practiceChooseLibrary()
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
        if openedOnlyForPractice { practiceProgress?(.submitted) }
        let submitted = query
        pump = Task {
            do {
                let reply = try await practiceEngine.practice(.complete)
                try Task.checkCancellation()
                if query == submitted {
                    practiceResult = reply
                    apply(reply.state)
                    if openedOnlyForPractice, let citation = reply.completed { practiceCompleted?(citation, reply.cited) }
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
        if returnPending && !isDelivering { retireReturn() }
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

    func chooseWord(_ word: String) {
        guard state?.query == query, !composingText, resultSections.contains(where: { $0.word == word }) else { return }
        type(word)
        focusSearch()
    }

    func type(_ text: String) {
        guard text != query else { return }
        if isOpening || practicing { pendingReturn = nil }
        if readingScreen { cancelScreenSearch() }
        if isOpening || libraryComing { editedDuringOpen = true }
        if selectionIsComing { selectionShown(false) }
        highlightHidden = true
        searchSelectionIsSeeded = false
        query = text
        failure = nil
        // The accepted press owns its preview until the engine answers.
        if !isOpening, !practicing, returnPending || isDelivering {
            inputs &+= 1
            lastTyped = inputs
            searchAfterReturn = true
        } else {
            send(.type(query: text))
        }
    }

    /// Commands start with an empty Search at once: what is typed from here on looks for a command.
    func openCommands() {
        // A second press while they open must not take back what was typed since the first.
        guard inFlight?.opensPalette != true, !outbox.contains(where: { $0.intent.opensPalette }) else { return }
        let sent = inputs
        send(.openPalette(target: focusedEdit))
        if inputs != sent { query = "" }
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

    func readPagePhoto() {
        guard !isSearchingScreen, !choosingLibrary, let panel, panel.pickerIsOpen else { return }
        retireReturn()
        closeEditing(refocus: false)
        let chooser = NSOpenPanel()
        chooser.allowedContentTypes = [.jpeg, .png, .heic]
        chooser.message = title(.readPagePhoto)
        choosingLibrary = true
        let generation = openingGeneration
        chooser.beginSheetModal(for: panel) { [weak self] response in
            guard let self else { return }
            choosingLibrary = false
            guard openingGeneration == generation, panel.pickerIsOpen, response == .OK, let url = chooser.url else {
                restoreSearchFocus()
                return
            }
            readingScreen = true
            failure = nil
            screenSearch = Task { [weak self] in
                guard let self, !Task.isCancelled else { return }
                defer {
                    if !Task.isCancelled {
                        readingScreen = false
                        screenSearch = nil
                        restoreSearchFocus()
                    }
                }
                do {
                    let image = try await PagePhoto.load(url)
                    let text = try await ScreenText.read(image).joined(separator: "\n")
                    guard !Task.isCancelled, panel.pickerIsOpen, generation == openingGeneration else { return }
                    readingScreen = false
                    guard !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
                        return refuse(PickerWords.text(.photoUnreadable))
                    }
                    await PagePhoto.review(image, text: text, in: panel, copy: copyText)
                } catch {
                    if !Task.isCancelled { refuse(PickerWords.text(.photoUnreadable)) }
                }
            }
        }
    }

    private func startScreenSearch(copied: Bool) {
        guard !isSearchingScreen, let panel, panel.pickerIsOpen else { return }
        retireReturn()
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
                                panel.fitFrame()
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

    /// Intents go to the engine one at a time, in order. Typing coalesces:
    /// only the newest text waits behind the request in flight.
    func send(_ intent: PickerIntent) {
        guard opening != nil, !isOpening, !isDelivering else { return }
        guard practicing ? intent.practiceRequest != nil
            : intent.press != nil || libraryReady || libraryLoading || inPalette || intent.opensPalette ||
                intent.isNoticeFeedback || intent.isAddition || intent.isSurface || intent.isDocumentChoice else { return }
        if !intent.isPassive, intent.press == nil { inputs &+= 1 }
        if case .type = intent { lastTyped = inputs }
        let copy: RowCopy?
        if case let .rowAction(action, _) = intent,
           [.copyCitation, .copyEntry, .copyKey, .copyDoi, .copyBibtex, .copyRis, .copyCslJson,
            .copyLink, .copyAtTimestamp, .copyAiQuestion, .copySelection, .copyPdfPath].contains(action) {
            copy = (beginCopyPress(), beginRowCopy())
        } else {
            copy = nil
        }
        if case let .details(details, _, _) = intent, let target = intent.detailsTarget { sentDetails[target] = details }
        let searchStarted: ContinuousClock.Instant? = if case .type = intent { Diagnostics.timingStart() } else { nil }
        if let last = outbox.last, intent.replacesAdjacent(last.intent) {
            outbox[outbox.count - 1] = (intent, lastTyped, searchStarted, copy)
        } else {
            outbox.append((intent, lastTyped, searchStarted, copy))
        }
        guard pump == nil else { return }
        pump = Task { [weak self] in await self?.drain() }
    }

    private func drain() async {
        var paletteEffect: (effect: PickerEffect, query: String, highlight: ItemRef?)?
        while !Task.isCancelled, !outbox.isEmpty {
            let (intent, typed, searchStarted, copy) = outbox.removeFirst()
            // A second Return does nothing after the first ran a command, and must not cancel it.
            if !intent.isPassive, intent.press == nil { paletteEffect = nil }
            if let press = intent.press,
               (!current(press) && !intent.choosesRow) || opening == nil || isOpening || isSearchingScreen || composingText { continue }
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
                // A file may finish opening after the picker has hidden or moved on.
                // Release its text before processing any subsequent Read.
                if case let .reading(value)? = next.effect, !value.turned,
                   opening == nil || isOpening || panel?.pickerIsOpen != true ||
                   next.query != query || next.revision < (state?.revision ?? 0) {
                    _ = try await engine.act(.closeReading)
                    continue
                }
                // Undo took a library switch back. What was typed since then is a search in that library.
                if case .reopenLibrary? = next.effect, opening != nil {
                    useSavedLibrary()
                    editedDuringOpen = typed != lastTyped
                    return
                }
                if let press = intent.press, !current(press) { continue }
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
                    if next.revision >= (state?.revision ?? 0) || practicing {
                        apply(next, after: intent, typed: typed)
                        if next.query == query {
                            Diagnostics.timing("input-to-rows", since: searchStarted,
                                               word: opening?.app?.lowercased() == "com.microsoft.word")
                        }
                    }
                    // What the palette or Return asks waits until the search settles on the
                    // same query and highlight; a row menu's copy or open happens now.
                    if let effect = next.effect, next.revision == state?.revision {
                        switch intent {
                        case .enter:
                            if currentQuery {
                                paletteEffect = (effect, next.query, next.highlight)
                            }
                        default:
                            if let (stillCurrent, write) = copy {
                                if stillCurrent() { performEffect(effect, copy: write) }
                            } else {
                                performEffect(effect)
                            }
                        }
                    }
                    if case .move = intent { revealHighlight() }
                    take(next)
                }
            } catch {
                guard !Task.isCancelled else { return }
                guard opening != nil, !isOpening else { continue }
                if intent.isPassive, !(error as? LinkError == .changed) { continue }
                if error as? LinkError == .changed, practicing {
                    endPractice()
                    failure = .operation(error)
                    return
                }
                failure = .operation(error)
                pendingReturn = nil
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
                                           reload: nil, resume: true, rowsFirst: opening.rowsFirst, site: opening.site, summoned: false, writerToken: opening.writerToken))
                    return
                }
                // The engine refuses what was typed ahead too. After the last of it, show what it kept.
                let refused = query
                if !practicing, !outbox.contains(where: { !$0.intent.isPassive }), let opening,
                   let kept = try? await engine.readFormat(for: opening), !Task.isCancelled,
                   self.opening == opening, query == refused {
                    retireReturn()
                    query = kept.query
                    apply(kept)
                }
            }
        }
        pump = nil
        applyPushed()
        refreshPeek()
        if deliverAnswer() { return }
        resumeSearch()
        if let paletteEffect, settled, query == paletteEffect.query, highlight == paletteEffect.highlight {
            performEffect(paletteEffect.effect)
        }
        consumePracticeReturn()
    }

    private func resumeSearch() {
        guard searchAfterReturn, opening != nil, !isOpening else { return }
        searchAfterReturn = false
        send(.type(query: query))
    }

    private func consumePracticeReturn() {
        guard practicing, settled, pendingReturn.take()?.query == query else { return }
        completePractice()
    }

    private func applyPushed() {
        guard pump == nil, let next = pushed.take(), opening != nil, !isOpening, !practicing,
              next.query == query, next.revision > (state?.revision ?? 0) else { return }
        apply(next)
    }

    private func apply(_ next: PickerState, after intent: PickerIntent? = nil, typed: UInt64? = nil) {
        let previous = state
        if next.querySet, typed == lastTyped, !composingText {
            query = next.query
            searchSelectionIsSeeded = next.querySelected == true
            if case .screenText? = intent { copiedScreenshot = screenTextFromClipboard }
        }
        if case .selected? = intent, selectionIsComing { selectionShown(next.querySelected == true && query == next.query) }
        if let editingTarget, editingTarget.occurrence == nil, promotedEditingOccurrence == nil {
            if let previous = entry(editingTarget),
               let promoted = next.citation.first(where: {
                   $0.editTarget.index == previous.editTarget.index && $0.row.id == editingTarget.item
               }) {
                promotedEditingOccurrence = promoted.occurrence
            }
        }
        state = next.withoutEffect
        if openedOnlyForPractice, practicing, next.query == query, practiceResult?.completed == nil {
            // Keep the page number in sight while the name alone already matches.
            let typed = query.lowercased()
            let unfinished = practiceWords.map { $0 != typed && $0.hasPrefix(typed) } ?? false
            practiceProgress?(practiceResult?.preview == nil || unfinished ? .opened : .typed)
        }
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
        announcer.update(next.announcement, query: next.query) { [weak self] in $0.post(in: self) }
    }

    func move(_ step: Int) {
        send(.move(shown: state?.revision, step: Int64(step)))
    }

    func highlight(_ item: ItemRef) {
        guard item != (queuedHighlight ?? highlight) else { return }
        send(.highlight(item: item))
    }

    func add(details: ItemRef? = nil) {
        guard !isSearchingScreen, editing == nil, !inPalette else { return }
        send(.add(details: details, shown: state?.revision))
        NSHapticFeedbackManager.defaultPerformer.perform(.alignment, performanceTime: .now)
        // Until the engine clears the field, typing starts the next search.
        selectSearch()
    }

    /// Keeps what was found, or what the open details say, and goes on searching.
    func addAndSearch() {
        let details = editing
        closeEditing(refocus: false)
        closeCitationDetails()
        add(details: details)
    }

    private func selectSearch() {
        focusSearch(caretAtEnd: false)
        searchField?.currentEditor()?.selectAll(nil)
        searchSelectionIsSeeded = true
    }

    func toggle(_ item: ItemRef) {
        let adding = !isAdded(item)
        send(.toggle(item: item, target: nil))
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

    func reorder(_ target: CitationTarget, by step: Int) {
        guard let occurrence = entry(target)?.occurrence else { return }
        send(.reorder(item: target.item, occurrence: occurrence, step: Int64(step)))
    }

    func repeatReference(_ target: CitationTarget) {
        if let occurrence = entry(target)?.occurrence { send(.repeat(occurrence: occurrence)) }
    }

    func previewFormat(_ request: PickerFormatPreviewRequest) async throws -> PickerFormatPreviewResult {
        try await engine.requestPickerFormatPreview(request)
    }

    func formatMenu(_ request: PickerFormatMenuRequest) async throws -> PickerFormatMenu {
        try await engine.requestPickerFormatMenu(request)
    }

    /// A reference's details as the popover shows them: what was last sent
    /// while its reply is on the way, else what the engine holds.
    func details(for item: ItemRef) -> PickerDetails {
        guard let entry = entry(item) else { return .empty }
        return details(for: citationTarget(for: entry))
    }

    func details(for target: CitationTarget) -> PickerDetails {
        if target == editingTarget, let citationDraft { return citationDraft }
        let entry = entry(target)
        return sentDetails[entry?.target ?? target] ?? sentDetails[target] ?? entry?.details ?? .empty
    }

    /// The locator kind shown: one chosen on a blank value waits here until a value is typed.
    func locatorKind(for item: CitationTarget) -> LocatorTerm {
        chosenKind[item] ?? details(for: item).locator?.term ?? entry(item)?.locatorKind ?? .page
    }

    func changeDetails(_ item: CitationTarget, to details: PickerDetails, keepSearch: Bool = false) {
        guard let entry = entry(item), details != self.details(for: item) else { return }
        if editingInPopover, editingTarget == item {
            citationDraft = details
            return
        }
        if !entry.added, !keepSearch { query = "" }
        send(.details(details: details, keepSearch: keepSearch ? true : nil, target: entry.editTarget))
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
        guard query.isEmpty, !added.isEmpty, let state else { return false }
        send(.backspace(shown: state.revision))
        focusSearch()
        return true
    }

    /// Execute the first applicable step using the current native controls.
    func escape(returningToSearch: Bool = false) -> Bool {
        retireReturn()
        // These operations belong to AppKit and can precede the first engine screen.
        if readingScreen { cancelScreenSearch(); return true }
        guard let screen else { return escapeClientProblem() }
        for step in screen.escapeSteps {
            switch step {
            case .popover:
                if keyboardHelpOpen { keyboardHelpOpen = false; focusSearch(); return true }
                if formatMenuOpen { closeFormatMenu(); return true }
                if editingInPopover { closeEditing(); return true }
                if editing != nil { closeCitationDetails(); return true }
                if explainingFormat != nil { closeWhyFormat(); return true }
            case .details:
                if citationDetailsOpen { closeCitationDetails(); return true }
            case .peek:
                if peek != nil { peekOverride = false; setPeek(nil); return true }
            case .palette:
                if escapeClientProblem() { return true }
                if inPalette { send(.closePalette); focusSearch(); return true }
            case .search:
                if returningToSearch, searchVisible, searchField != nil { focusSearch(); return true }
            case .query:
                if !practicing, !query.isEmpty { clearSearch(); return true }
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
        if isDelivering { searchAfterReturn = true }
        else { send(.clearSearch) }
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

    func isOriginalTarget(_ pid: Int32) -> Bool {
        opening != nil && targetPID == pid && !pasteTargetChanged
    }

    /// An activation while the panel stays open cannot retarget this citation.
    func pasteTargetActivated(_ pid: Int32) {
        if panel?.checkingLibrary == true, pid == ProcessInfo.processInfo.processIdentifier { return }
        guard opening != nil, let targetPID, pid != targetPID, !pasteTargetChanged else { return }
        pasteTargetChanged = true
        refreshPasteDecision()
    }

    private func selectionShown(_ shown: Bool) {
        selectionIsComing = false
        guard !shown else { return }
        selectionStayedHidden = true
        refreshPasteDecision()
    }

    private func refreshPasteDecision(updateNotice: Bool = true, pasteEnabled: Bool? = nil) {
        guard let enabled = pasteEnabled ?? catalog?.pasteEnabled else { return }
        let previous = pasteDecision
        let decision = pasteTargetChanged ? IbisTargetChanged : nativePasteDecision(targetPID ?? 0, enabled)
        pasteDecision = selectionStayedHidden && decision == IbisPasted ? IbisSelectionNotShown : decision
        if updateNotice, pasteDecision != previous {
            send(.presentation(presentation: presentation()))
        }
    }

    // MARK: Delivery

    private var composingText: Bool {
        [searchField, locatorField].contains { ($0?.currentEditor() as? NSTextView)?.hasMarkedText() == true }
    }

    /// A row can ask the engine for text or for a file before it writes the pasteboard.
    func beginCopyPress() -> () -> Bool {
        deliveryMarks.wrappingAdd(1, ordering: .releasing)
        let mark = deliveryMark
        return { [weak self] in self?.current(mark) == true }
    }

    /// Retire both a queued press and a grant still on its way.
    func retireReturn() {
        deliveryMarks.wrappingAdd(1, ordering: .releasing)
        pendingReturn = nil
        answered = nil
        waitingFor = nil
    }

    private func current(_ mark: UInt64) -> Bool {
        deliveryMark == mark && panel?.leavingPicker != true
    }

    private func endDelivery() {
        deliveryTask = nil
        writingCitation = false
        waitingFor = nil
        isDelivering = false
        resumeSearch()
    }

    /// A reply belongs to the press that requested it.
    private func take(_ next: PickerState) {
        if let delivery = next.deliver, current(delivery.press), !composingText { answered = delivery }
    }

    @discardableResult
    private func deliverAnswer() -> Bool {
        guard let delivery = answered.take(), current(delivery.press), !Task.isCancelled else { return false }
        deliverCitation(delivery)
        return true
    }

    /// Return, the main button, a delivery command or a chosen row. The engine
    /// knows what each screen showed and decides whether this delivers, now or
    /// once the library is read.
    func deliver(_ variant: DeliveryVariant = .primary, copy: Bool = false, clicked: ItemRef? = nil, runAction: Bool = false) {
        guard opening != nil, !isDelivering, !isSearchingScreen, !composingText else { return }
        // The rows are about to be read again, so a clicked one must not become a Return for another.
        if isOpening, clicked != nil, !practicing { return }
        guard !returnPending else { return }
        deliveryMarks.wrappingAdd(1, ordering: .releasing)
        ibis_native_pressed()
        if choosingForHome, clicked == nil, screen?.enterAction == .deliver {
            openHomeWithCitation()
        } else if practicing, runAction, let item = clicked ?? highlight,
                  rows.contains(where: { $0.id == item && $0.command != nil }), state?.query == query {
            // Only a command the person saw can run. A late match never takes Return.
            guard settled else { return }
            send(.enter(clicked: item, copy: false, page: nil, press: deliveryMark, runAction: true,
                        seen: nil, shown: state?.revision, variant: .primary))
        } else if isOpening || practicing {
            pendingReturn = (query, variant, copy, runAction)
            consumePracticeReturn()
        } else {
            if variant == .referenceList {
                setPeek(nil)
                closeEditing(refocus: false)
            }
            pressStarted = Diagnostics.timingStart()
            send(.enter(clicked: clicked, copy: copy, page: nil, press: deliveryMark, runAction: runAction, seen: nil,
                        shown: state?.revision, variant: variant))
        }
    }

    private func openHomeWithCitation() {
        guard settled, !citation.isEmpty, let panel, let open = panel.openHome else { return }
        let references = citation.map { $0.row.id }
        panel.dismiss()
        open(references)
    }

    private func deliverCitation(_ press: PickerDelivery) {
        guard let opening, !isDelivering, !isSearchingScreen, !composingText else { return }
        if choosingForHome { return openHomeWithCitation() }
        let attempt = press.press
        let toEditor = editorRequest != nil
        let footer = pasteDecision
        let document = openDocument
        if !toEditor { refreshPasteDecision(updateNotice: false) }
        let refusal = pasteDecision?.copyReason
        let writeCitation = toEditor ? nil : beginCitationWrite()
        let wordDestination = self.wordDestination
        let generation = openingGeneration
        isDelivering = true
        // The engine pastes only on the first claim of this id, in any process.
        let request = PickerDeliverRequest(contentHash: press.contentHash,
                                           delivery: UUID().uuidString.replacingOccurrences(of: "-", with: "").lowercased(),
                                           intent: press.intent, refusal: refusal, ticket: press.ticket)
        let waiting = press.waiting.map { words in
            Task {
                try await Task.sleep(for: .milliseconds(500))
                guard current(attempt) else { return }
                waitingFor = words
                NoticeHUD.announce(words)
            }
        }
        deliveryTask = Task { [self] in
            var reopen = false
            var retry = false
            defer {
                waiting?.cancel()
                // A copy, or a paste refused before it began, never took it.
                wordDestination?.stopReading()
                if isDelivering { endDelivery() }
            }
            guard current(attempt) else { return }
            do {
                var published: UInt32?
                var result = try await engine.deliver(request, started: pressStarted, current: { [weak self] in
                    guard let self, self.current(attempt) else { return false }
                    // A Word reservation has already hidden its own window.
                    if self.opening == nil { return true }
                    // A placeholder belongs to the accepted press. A passive search
                    // reply can replace the rows before the grant arrives.
                    let ticket = press.placeholder == true ? press.ticket : self.state?.screen.preview?.ticket
                    return request.ticket == ticket
                }, pasteCurrent: { [weak self] in
                    self?.deliveryMark == attempt
                }, copyCurrent: copyCurrent, wordDestination: { [weak self] in
                    guard self?.current(attempt) == true else { return .elsewhere }
                    return wordDestination?.answer ?? .elsewhere
                }, write: { [weak self] grant in
                    guard let self, self.opening != nil else { return nil }
                    // Word only reserves the turn here. Its helper still needs permission.
                    self.writingCitation = grant.word == nil
                    let receipt: UInt32
                    reopen = grant.reopen == true
                    if let editor = grant.editor {
                        let copied = editor.copy ? self.beginCitationWrite()?(grant) ?? 0 : 0
                        receipt = grant.plan.action == .sendToEditor ? 1 : copied
                    } else {
                        // Word may take it as a live citation: the clipboard waits.
                        if grant.word != nil {
                            receipt = WordPane.held
                        } else {
                            receipt = writeCitation?(grant) ?? 0
                            if receipt != 0 { published = receipt }
                        }
                        // A plain copy can keep the picker open until the clipboard is confirmed.
                        if self.current(attempt), (grant.plan.action == .paste && receipt != 0) || grant.destinationSend != nil {
                            self.panel?.dismiss(forDelivery: true)
                        }
                    }
                    return receipt
                })
                // The clipboard can change while the receipt is coming back.
                if let published, case .copied? = result?.effect, !copyCurrent(published) {
                    let changed = PickerDeliveryReceiptRequest(delivery: request.delivery,
                                                              effect: .copied(reason: .clipboardChanged), word: nil)
                    result = (try? await engine.requestPickerDeliveryReceipt(changed)) ??
                        DeliveryReceipt(copiedText: nil, countsForLogin: false, effect: .writeFailed, fix: nil,
                                        needsAttention: true, sayOutside: true, show: true,
                                        text: PickerWords.text(.deliveryClipboardChanged))
                }
                if let result, case .stopped = result.effect {
                    if generation == openingGeneration, self.opening != nil, !isOpening {
                        await refreshState(generation)
                        if generation == openingGeneration { NoticeHUD.announce(result.text) }
                    }
                    return
                }
                guard current(attempt) else {
                    if let result {
                        loginOffer?.recordCitationDelivery(result)
                        didReceiveDelivery?(result.text, result.effect)
                        if generation == openingGeneration, self.opening != nil, !isOpening {
                            if !searchAfterReturn, case .destinationSent = result.effect { query = "" }
                            await refreshState(generation)
                        }
                        if case .writeFailed = result.effect { return }
                        didDeliver?()
                    }
                    return
                }
                guard let result else {
                    panel?.dismiss(forDelivery: true)
                    query = ""
                    hiddenDraft = .empty
                    didDeliver?()
                    endDelivery()
                    return
                }
                loginOffer?.recordCitationDelivery(result)
                // The citation may be in the document. The person looks there, and Return can't send it again.
                if case .unknown(.noAnswer) = result.effect { panel?.dismiss(forDelivery: true) }
                if case .writeFailed = result.effect {
                    if result.fix == .allowAutomation, !Self.showedAutomation {
                        Self.showedAutomation = true
                        Self.openPrivacy("Privacy_Automation")
                    }
                    reopen = false
                    if panel?.pickerIsOpen == false {
                        retry = wordDestination?.active != nil
                        if !retry { didReceiveDelivery?(result.text, result.effect) }
                    } else {
                        await refreshState(generation)
                    }
                } else {
                    if case .copied = result.effect, panel?.pickerIsOpen == true {
                        panel?.dismiss(forDelivery: true)
                    }
                    let willReopen = reopen && panel?.pickerIsOpen == false
                    if !willReopen && result.show {
                        if result.sayOutside, panel?.pickerIsOpen != true {
                            didReceiveDelivery?(result.text, result.effect)
                        } else {
                            NoticeHUD.announce(result.text)
                        }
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
                // Writer can refuse after the person has summoned a new picker.
                if let refusal = error as? EngineClient.Rejected, refusal.data.reason == .notTaken {
                    if !current(attempt) || panel?.pickerIsOpen == false {
                        didReceiveDelivery?(refusal.data.text, .writeFailed)
                    }
                } else {
                    guard current(attempt) else { return }
                    failure = .operation(error)
                }
                if generation == openingGeneration { await refreshState(generation) }
            }
            if current(attempt) {
                endDelivery()
                // The picker is still open after a failed Return: its footer catches up with
                // the decision checked at Return, so the next Return does what it says.
                if pasteDecision != footer {
                    send(.presentation(presentation: presentation()))
                }
                if reopen || retry, panel?.pickerIsOpen == false {
                    openDocument = document
                    open(PickerOpenRequest(app: opening.app, appRun: opening.appRun, editor: nil,
                                           file: opening.file, historyDocument: opening.historyDocument,
                                           identity: opening.identity, language: opening.language,
                                           presentation: initialPresentation(), reload: nil, resume: true,
                                           rowsFirst: opening.rowsFirst, site: opening.site, summoned: false, writerToken: opening.writerToken))
                    panel?.show(takeFocus: retry)
                }
            }
        }
    }

    private static func beginNativeCitationWrite() -> ((PickerDeliverResult) -> UInt32)? {
        let token = ibis_native_begin(true)
        guard token != 0 else { return nil }
        return { grant in
            write(token, grant.text, grant.html, grant.rtf, paste: grant.plan.action == .paste, giveBack: grant.giveBack)
        }
    }

    private static func write(_ token: UInt32, _ text: String, _ html: String?, _ rtf: String?,
                              paste: Bool, giveBack: Bool) -> UInt32 {
        withUtf8(text) { text in
            withUtf8(html) { html in
                withUtf8(rtf) { rtf in ibis_native_write(token, text, html, rtf, paste, giveBack) }
            }
        }
    }

    /// The session as the engine holds it now, read without changing it.
    private func refreshState(_ generation: UInt64) async {
        guard let opening, let saved = try? await engine.readFormat(for: opening),
              generation == openingGeneration else { return }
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
                let reply = try await engine.requestPickerWhyFormat(request)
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
        guard showsList, !citationDetailsOpen else { return }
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
        if practicing { highlight(item) }
        deliver(clicked: item)
    }

    func openCitationDetails() {
        guard canOpenCitationDetails, let shelf = screen?.shelf else { return }
        if case let .edit(target) = shelf, target.occurrence != nil {
            editInContext(target)
            return
        }
        closeFormatMenu(refocus: false)
        closeWhyFormat(refocus: false)
        closeEditing(refocus: false)
        // The references take the arrows and Delete, so the search gives up the keyboard.
        panel?.makeFirstResponder(nil)
        citationDetailsOpen = true
        if case let .edit(target) = shelf { edit(target) }
        refreshPeek()
    }

    func closeCitationDetails() {
        guard citationDetailsOpen else {
            if editingInPopover { closeEditing() }
            return
        }
        citationDetailsOpen = false
        // The editor replaced the scroll view. Restore the same viewport,
        // including a clicked result that was only partly visible.
        if showsList { revealRequest = resultsOffset }
        closeEditing(refocus: false)
        refreshPeek()
        focusSearch()
    }

    /// The view captures the revision alongside the row or shelf it drew.
    func citationDrag(item: ItemRef? = nil, revision: UInt64?) -> NSItemProvider {
        guard settled, !isDelivering, !practicing, !inPalette, let state, revision == state.revision,
              state.screen.deliveryPlan.action != .sendToEditor,
              item.map({ id in rows.contains { $0.id == id && $0.command == nil } }) ?? (state.screen.preview != nil) else {
            return NSItemProvider()
        }
        let request = PickerDragRequest(item: item, revision: state.revision)
        guard let payload = try? engine.drag(request) else { return NSItemProvider() }
        return PickerCitationDrag.provider(payload)
    }

    func offersReferenceFile(_ item: ItemRef) -> Bool {
        opening != nil && !practicing && !inPalette && screen?.rowMenus
            .first(where: { $0.items.contains(item) })?.groups
            .contains(where: { $0.commands.contains(where: { $0.id == .revealPdf }) }) == true
    }

    /// Use the same engine-resolved local PDF that the reader and Finder action use.
    func referenceFile(_ item: ItemRef) async throws -> URL {
        guard offersReferenceFile(item), let state else { throw CocoaError(.fileNoSuchFile) }
        let request = PickerPeekRequest(includePdf: true, item: item, revision: state.revision)
        let peek = try await engine.renderedPeek(request)
        guard let uri = peek.fileUri, let file = URL(string: uri), file.isFileURL,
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
        return provider
    }

    func drop(_ files: [URL]) { panel?.dropped(files) }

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

    /// A staged occurrence can be edited without adding a search suggestion or changing the query.
    func editInContext(_ target: PickerEditTarget) {
        guard target.revision == state?.revision,
              let entry = citation.first(where: { $0.editTarget == target }) else { return }
        guard entry.added else { edit(target); return }
        closeEditing(refocus: false)
        closeWhyFormat(refocus: false)
        closeFormatMenu(refocus: false)
        let item = entry.target
        kindBeforeDraft = chosenKind[item]
        citationDraft = details(for: item)
        editingTarget = item
        formExamples = []
        examples(for: item)
    }

    func applyCitationDraft() {
        guard let item = editingTarget, let details = citationDraft else { return }
        closeEditing()
        chosenKind[item] = nil
        changeDetails(item, to: details)
    }

    func edit(_ target: PickerEditTarget?) {
        guard let target, target.revision == state?.revision,
              let entry = citation.first(where: { $0.editTarget == target }) else { return }
        edit(entry.target)
    }

    func edit(_ target: CitationTarget) {
        guard let entry = entry(target) else { return }
        if editingInPopover { closeEditing(refocus: false) }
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

    func addPage(_ target: PickerEditTarget?) {
        guard let target, target.revision == state?.revision, !citationDetailsOpen, !editingInPopover,
              let entry = citation.first(where: { $0.editTarget == target }) else { return }
        closeWhyFormat(refocus: false)
        closeFormatMenu(refocus: false)
        promotedEditingOccurrence = nil
        editingTarget = entry.target
        DispatchQueue.main.async { [weak self] in self?.locatorField?.focus(caretAtEnd: true) }
    }

    func closeEditing(refocus: Bool = true) {
        guard let item = editingTarget else { return }
        if editingInPopover {
            chosenKind[item] = kindBeforeDraft
            kindBeforeDraft = nil
            citationDraft = nil
        }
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
        if let id = item ?? queuedHighlight, !references.contains(where: { $0.id == id }) { return }
        let reference = queuedHighlight ?? peekTarget?.id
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
        guard opening != nil, !practicing, !isOpening, !formatMenuOpen, !citationDetailsOpen,
              peekOverride ?? previewPanel else {
            setPeek(nil)
            return
        }
        let target = peekTarget?.id
        setPeek(target)
        if peekRequest?.revision != state?.revision {
            renderedPeek = nil
            peekTask?.cancel()
            peekRequest = nil
        }
        guard settled, let item = peekRow?.id, let revision = state?.revision else { return }
        let request = PickerPeekRequest(includePdf: nil, item: item, revision: revision)
        guard request != peekRequest else { return }
        peekTask?.cancel()
        peekRequest = request
        peekTask = Task { [weak self, engine] in
            let preview = try? await engine.renderedPeek(request)
            guard !Task.isCancelled, let self, peekRequest == request else { return }
            guard settled, state?.revision == request.revision, peekTarget?.id == request.item else {
                peekRequest = nil
                return
            }
            if preview == nil { peekRequest = nil }
            renderedPeek = preview
        }
    }

    private func examples(for target: CitationTarget) {
        formsTask?.cancel()
        guard let preview = state?.screen.preview, !preview.ticket.isEmpty,
              let entry = entry(target) else { return }
        let request = PickerFormsRequest(contentHash: preview.contentHash, item: entry.editTarget.index, ticket: preview.ticket)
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
    var occurrence: UInt64? { editTarget.occurrence }
    var target: CitationTarget { CitationTarget(item: row.id, occurrence: occurrence) }
}

private extension PickerState {
    /// An effect is carried out once. It can hold a file's text, so the shown state never keeps it.
    var withoutEffect: PickerState {
        guard effect != nil else { return self }
        return PickerState(
            addedLabel: addedLabel, announcement: announcement, canKeepOrder: canKeepOrder, canRedo: canRedo,
            canUndo: canUndo, citation: citation, citationDecided: citationDecided, countLabel: countLabel,
            deliver: deliver, effect: nil, format: format, formatHeld: formatHeld, formatScope: formatScope,
            forms: forms, highlight: highlight, keepOrder: keepOrder, keptSeconds: keptSeconds, palette: palette,
            query: query, querySelected: querySelected, querySet: querySet, readsAs: readsAs, resumed: resumed,
            revision: revision, screen: screen, status: status, suggestion: suggestion,
            suggestionPending: suggestionPending)
    }
}

private extension PickerIntent {
    var opensPalette: Bool { if case .openPalette = self { true } else { false } }

    var isDocumentChoice: Bool {
        switch self {
        case .suggestDocument, .useDocumentLibrary, .dismissSuggestion: true
        default: false
        }
    }

    var isAddition: Bool {
        switch self {
        case .lookupPdf, .lookupText, .addReference, .lookupBibtex, .confirmLookup, .cancelLookupPreview, .dismissOnlineResult,
             .online(.enableOnlineLookup, _), .online(.addLookupBibtex, _), .online(.addLookupZotero, _), .online(.undoLookup, _),
             .saveCitationKeys:
            true
        default: false
        }
    }

    var isNoticeFeedback: Bool {
        switch self {
        case .noticeContext, .noticeFeedback, .presentation, .inputUsed, .refreshNotice, .noticeInteraction, .closeReading: true
        default: false
        }
    }

    var isSurface: Bool {
        switch self {
        case .setKeepOpen, .toggleKeepOpen, .toggleLargerPicker: true
        default: false
        }
    }

    // Later typing retires the delivery but keeps the row choice.
    var choosesRow: Bool {
        if case .enter(.some, _, _, _, false, _, _, _) = self { return true }
        return false
    }

    /// The input a press was made at.
    var press: UInt64? {
        if case let .enter(_, _, _, press, _, _, _, _) = self { return press }
        return nil
    }

    var detailsTarget: CitationTarget? {
        if case let .details(_, _, target) = self { return CitationTarget(item: target.item, occurrence: target.occurrence) }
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
