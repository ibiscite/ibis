import AppKit
import CIbisNative
import Combine
import UniformTypeIdentifiers

@MainActor
final class HomeStore: ObservableObject {
    @Published private(set) var readingSize: TextSize = .default

    func followSettings(of picker: SceneDriver) {
        picker.$textSize.removeDuplicates().assign(to: &$readingSize)
        picker.$homeShortcuts.assign(to: &$shortcuts)
    }

    var reviewSidebar: [ReviewAnchor: CGRect] = [:]
    var reviewSheet: [ReviewAnchor: CGRect] = [:]
    var didShowAction: ((HomeAction, @escaping () -> Void) -> Void)?
    @Published private(set) var model: HomeModel?
    @Published private(set) var section: HomeSection = .library
    @Published private(set) var document: HomeDocument?
    @Published private(set) var library: HomeLibraryView?
    @Published private(set) var libraryReadError: String?
    @Published private(set) var libraryFilters = LibraryFilters()
    @Published private(set) var librarySearchRequest = 0
    var librarySelection: ItemRef? { chosen.count == 1 ? chosen.first : nil }
    @Published private(set) var libraryLoading = false
    /// Beside the list, or over it in a narrow window.
    enum LibraryPane { case reference, card }
    @Published var libraryPane: LibraryPane?
    @Published private(set) var showingLibraryCheck = false
    @Published private(set) var libraryFocusRequest = 0
    @Published private(set) var libraryCard: HomeCard?
    private var libraryTask: Task<Void, Never>?
    private var selectingAll = false
    private var pendingLibraryFiles: [HomeLibraryChange] = []

    /// The library shown, and what can be done with its file.
    @Published private(set) var overview: HomeLibraryOverview?
    private var overviewTask: Task<Void, Never>?
    private var dropTask: Task<Void, Never>?
    @Published private(set) var libraryRows: [HomeLibraryRow] = []
    @Published private(set) var chosen: Set<ItemRef> = []
    @Published private(set) var reports: [HomeSection: HomeReport] = [:]
    @Published private(set) var savedFiles: [HomeSection: HomeReport] = [:]
    @Published private(set) var messages: [HomeSection: String] = [:]
    @Published private(set) var job: HomeJobState?
    @Published private(set) var busy = false
    /// Something the person made is being written. Quit and closing the window wait for it.
    private(set) var saving = false
    /// The last save didn't succeed, so what it held is only on screen.
    private(set) var unsaved = false
    @Published var addingReference = false
    @Published var referenceInput = ""
    @Published private(set) var reportCard: HomeCard?
    @Published private(set) var card: HomeCard?
    /// One sheet asks what to add and shows the engine's cards.
    var showingSheet: Bool {
        get { addingReference || card != nil }
        set {
            guard !newValue, !busy else { return }
            addingReference = false
            card = nil
            cardReport = nil
            if let pendingShare {
                self.pendingShare = nil
                share(pendingShare.references, asDraft: pendingShare.draft)
            } else { readSavedDocument() }
        }
    }
    @Published private(set) var bibliographies: [HomeSection: Bibliography] = [:]
    @Published private var styles: [HomeSection: SettingsCatalogueOption] = [:]
    var style: SettingsCatalogueOption? {
        get { styles[section] }
        set {
            guard style?.id != newValue?.id else { return }
            styles[section] = newValue
            renderShownBibliography()
        }
    }
    let fileSharing = FileSharingPicker()
    @Published private(set) var cardReport: HomeReport?
    @Published private(set) var reviewing: ChangeReview?

    var batchReview: ChangeReview? {
        get { reviewing?.changes.presentation == .batch ? reviewing : nil }
        set { if newValue == nil, !busy, reviewing?.changes.presentation == .batch { reviewing = nil } }
    }

    func inlineReview(at finding: Int? = nil) -> ChangeReview? {
        guard let reviewing, reviewing.section == section, reviewing.finding == finding,
              reviewing.changes.presentation != .batch else { return nil }
        return reviewing
    }
    @Published private(set) var receipt: ChangeReceipt?
    struct LibraryNotice: Identifiable {
        let id = UUID()
        let text: String
        var file: String?
        var change: Fingerprint?
        var problem = false
    }
    @Published private var notice: LibraryNotice?
    var libraryNotice: LibraryNotice? {
        get { notice }
        set { if notice?.problem != true || newValue != nil { notice = newValue } }
    }

    var filterValue: String { library?.scope ?? "" }

    @Published private var closedProblem: String?
    var libraryProblem: String? {
        let message = libraryReadError ?? messages[.library] ?? overview?.problem
        return message == closedProblem || (libraryRows.isEmpty && message == library?.matches) ? nil : message
    }

    var libraryAnnouncement: String? { libraryProblem ?? notice?.text }

    func dismissLibraryNotice() {
        if let problem = libraryProblem {
            closedProblem = problem
            messages[.library] = nil
        } else { notice = nil }
    }

    func libraryUndo() {
        if let undo = library?.undo { changeLibrary(.undo(change: undo.change)) }
    }

    @Published private(set) var recentDocuments: [URL] = []
    weak var aiAdditions: AiAdditions? {
        didSet {
            // Keep and Remove change the list, and so does an app that adds one.
            additionsObservation = aiAdditions?.$state.removeDuplicates().dropFirst()
                .receive(on: DispatchQueue.main).sink { [weak self] _ in self?.refreshLibrary() }
        }
    }
    private var additionsObservation: AnyCancellable?
    var startReferences: ((NSWindow?) -> Void)?
    private var pendingShare: (references: [ItemRef], draft: Bool)?
    private var pendingLibraryCheck = false
    private var checkReturnsToSearch = false

    /// A preview belongs to the tool section or the exact finding that requested it.
    struct ChangeReview: Identifiable {
        let id = UUID()
        let changes: ChangeSet
        let section: HomeSection
        let finding: Int?
        let fromLibraryCheck: Bool
        /// The request that makes exactly this change.
        let apply: HomeChange
        /// The document to check again once the change is made or undone.
        let recheck: String?
    }

    /// What the last applied change did, with its Undo.
    struct ChangeReceipt {
        let text: String
        let document: String
        enum Undo {
            case manuscript(Fingerprint)
            case bibliography(HomeChange)
        }
        let undo: Undo
    }

    /// The keys of this window, as saved in Settings.
    @Published var shortcuts: [HomeShortcut] = []
    weak var librarySearch: NSTextField?
    weak var window: NSWindow?
    @Published var quoteAction: QuoteOffers.Action?
    var openQuote: ((UUID) -> Void)?
    var openPreview: ((ItemRef) -> Void)?
    let openPicker: () -> Void
    let engine: EngineClient
    private let startHome: (HomeStartRequest) async throws -> EngineClient.HomeJobs
    private let noteRecentDocument: (URL) -> Void
    private var useLibrary: (URL) -> Void
    private let dropPDF: (String) -> Void
    private(set) var libraryFile: URL?
    private var libraryBasis: HomeBasis?
    /// The window shows another library now. What is still running here ends, and nothing else starts.
    private var retired = false
    private var draft: [ItemRef] = []
    private var task: Task<Void, Never>?
    private var pendingDocument: (url: URL, checkOnline: Bool)?
    private var copyToken: UInt32 = 0
    private var copyBibliographyOnReply = false
    private var pendingBibliography: (section: HomeSection, items: [ItemRef])?
    /// The checked document was saved again. Its list is read again once nothing else runs.
    private var savedDocument: String?
    /// The list on screen is being read again. It stays there until the new one takes its place.
    @Published private(set) var refreshing = false
    private var loading = false

    struct Bibliography {
        let text: String
        let html: String?
        let rtf: String?
    }

    @Published private(set) var evidence: Int?

    func showEvidence(_ index: Int) {
        guard !busy else { return }
        reviewing = nil
        evidence = index
    }

    func recheck(_ path: String) { run(.recheckDocument(path: path)) }

    /// The shown document's bibliography.
    var bibliography: Bibliography? { bibliographies[section] }

    /// The references Copy Bibliography is about: the document's, or the chosen ones.
    var shownItems: [ItemRef] {
        switch section {
        case .thisDocument: reports[.thisDocument]?.tools?.items ?? []
        case .library: selectedItems
        }
    }

    /// The open document first, then the system's recent ones the window can read.
    var sidebarDocuments: [URL] {
        let open = document.map { URL(fileURLWithPath: $0.path) }
        let readable = Set(model?.documentExtensions ?? [])
        let recent = recentDocuments.filter {
            readable.contains($0.pathExtension.lowercased()) && $0.standardizedFileURL != open?.standardizedFileURL
                && FileManager.default.isReadableFile(atPath: $0.path)
        }
        return (open.map { [$0] } ?? []) + recent
    }

    init(engine: EngineClient, libraryFile: URL?, openPicker: @escaping () -> Void,
         useLibrary: @escaping (URL) -> Void,
         dropPDF: @escaping (String) -> Void,
         startHome: ((HomeStartRequest) async throws -> EngineClient.HomeJobs)? = nil,
         noteRecentDocument: ((URL) -> Void)? = nil) {
        self.engine = engine
        self.startHome = startHome ?? engine.startHome
        self.noteRecentDocument = noteRecentDocument ?? { url in
            if Self.useSystemHistory && Self.persistentFile(url) {
                NSDocumentController.shared.noteNewRecentDocumentURL(url)
            }
        }
        self.libraryFile = libraryFile
        self.openPicker = openPicker
        self.useLibrary = useLibrary
        self.dropPDF = dropPDF
        recentDocuments = Self.recents()
        let written = engine.savedLibraries.stream
        Task { [weak self] in
            // Another page reads the list again when it comes back to it.
            for await _ in written { self?.refreshLibrary() }
        }
        let saved = engine.savedDocuments.stream
        Task { [weak self] in
            for await path in saved {
                guard let self else { return }
                savedDocument = path
                readSavedDocument()
            }
        }
    }

    /// Asks nothing online, and leaves any other report or an open review alone.
    private func readSavedDocument() {
        guard let path = savedDocument, !busy, !showingSheet, reviewing == nil else { return }
        savedDocument = nil
        guard reports[.thisDocument]?.tools?.path == path else { return }
        run(.checkDocumentLocal(path: path), in: .thisDocument)
    }

    func load() async {
        guard model == nil, !loading else { return }
        loading = true
        defer { loading = false }
        do {
            model = try await engine.requestHomeModel(.init(language: PickerWords.language))
            messages[section] = nil
            if !busy, let pendingShare {
                self.pendingShare = nil
                share(pendingShare.references, asDraft: pendingShare.draft)
            }
            if !busy { refresh() }
        } catch {
            if !Task.isCancelled { messages[section] = problem(error) }
        }
    }

    func select(_ section: HomeSection) {
        guard self.section != section, section != .thisDocument || document != nil else { return }
        if section != .library { leaveLibraryCheck() }
        if !busy { reviewing = nil }
        self.section = section
        if !busy, section == .library { readOverview(preservingRows: true) }
    }

    /// Returning from Documents restores a search. Switching lists starts with the whole new list.
    func visitLibrary(_ list: HomeLibraryListId?) {
        leaveLibraryCheck()
        // A document-specific filter belongs to Library, with no separate sidebar row.
        if section == .thisDocument, list == nil, case .citedIn = libraryFilters.list {
            select(.library)
        } else if libraryFilters.list == list {
            select(.library)
        } else if let list {
            show(list)
        } else {
            select(.library)
            clearFilters()
        }
    }

    /// Show the Library with one of its lists alone.
    func show(_ list: HomeLibraryListId) {
        leaveLibraryCheck()
        resetSelection()
        libraryFilters = LibraryFilters()
        libraryFilters.list = list
        if section != .library { select(.library) }
        readLibrary()
    }

    /// Runs the command a pressed key has here. While typing, Select All, Undo and Paste belong to the text.
    func press(_ event: NSEvent, typing: Bool) -> Bool {
        let modifiers = event.modifierFlags.intersection([.command, .shift, .option, .control])
        let character = event.shortcutCharacter?.lowercased()
        func pressed(_ character: String?) -> (HomeCommand, Int)? {
            for shortcut in shortcuts {
                if let index = shortcut.keys.firstIndex(where: {
                    PickerActionKey($0)?.matches(character, modifiers: modifiers) == true
                }) { return (shortcut.command, index) }
            }
            return nil
        }
        guard let (command, index) = pressed(character) ?? event.numberKey.flatMap({ pressed(String($0)) }) else { return false }
        return run(command, at: index, typing: typing)
    }

    /// `index` says which page a page key shows.
    @discardableResult
    func run(_ command: HomeCommand, at index: Int = 0, typing: Bool = false) -> Bool {
        let library = section == .library && !showingLibraryCheck && !busy
        switch command {
        case .findReferences:
            leaveLibraryCheck()
            if section == .library, let librarySearch {
                librarySearch.focus()
                if librarySearch.hasFocus { return true }
            }
            guard model != nil, !busy, !saving, !unsaved, !showingSheet,
                  let window, window.attachedSheet == nil,
                  window.makeFirstResponder(nil) else { return false }
            select(.library)
            librarySearchRequest += 1
        case .newReference:
            openAddReference()
        case .showDetails:
            guard library, librarySelection != nil || libraryPane != nil else { return false }
            toggleReferencePane()
        case .refreshLibrary:
            guard library else { return false }
            refresh()
        case .selectAll:
            guard library, !typing else { return false }
            if self.library?.canSelectAll == true { selectAllLibraryItems() }
        case .undoChange:
            guard library, !typing, self.library?.undo != nil else { return false }
            libraryUndo()
        case .pasteReferences:
            return !typing && pasteIntake()
        case .showPage:
            return select(index: index)
        }
        return true
    }

    func select(index: Int) -> Bool {
        guard let sections = model?.sections, sections.indices.contains(index) else { return false }
        if sections[index].section == .thisDocument && document == nil { chooseDocument(); return true }
        if sections[index].section == .library { leaveLibraryCheck(restoreFocus: true) }
        select(sections[index].section)
        return true
    }

    func setDraft(_ items: [ItemRef]) { draft = items }

    var canShareShown: Bool {
        guard !busy, !showingSheet else { return false }
        switch section {
        case .thisDocument: return reports[.thisDocument]?.tools?.pack != nil
        case .library: return !libraryRows.isEmpty && !libraryLoading && libraryReadError == nil
        }
    }

    func shareShown() {
        guard canShareShown else { return }
        switch section {
        case .thisDocument:
            if let source = reports[.thisDocument]?.tools?.pack { beginShare(source) }
        case .library:
            let items = selectedItems
            guard let library, acceptsList(items) else { return }
            // The whole list, with the rows that are not loaded yet.
            beginShare(items.isEmpty ? .shown(query: library.query) : .selection(items: items))
        }
    }

    func saveBibliography() {
        guard section == .thisDocument, canShareShown, let source = reports[.thisDocument]?.tools?.pack else { return }
        beginShare(source, way: .bibliography)
    }

    private func beginShare(_ source: HomePackSource, way: HomeShareAs? = nil) {
        guard !showingSheet else { return }
        // The card opens over the Library page, also when it shares the document's references.
        let page: HomeSection = switch source {
        case .checkedDocument, .document: .thisDocument
        case .draft, .selection, .shown: .library
        }
        run(.shareCard(source: source, style: style?.id, way: way), in: .library, on: basis(page))
    }

    func shareDraft() { share(draft, asDraft: true) }

    func share(_ items: [ItemRef], asDraft: Bool = false) {
        guard !items.isEmpty else { return }
        guard model != nil, !busy, !showingSheet else { pendingShare = (items, asDraft); return }
        // References from the picker name a library this window may not have read yet.
        guard asDraft || libraryBasis != nil else {
            pendingShare = (items, asDraft)
            readOverview()
            return
        }
        beginShare(asDraft ? .draft(items: items) : .selection(items: items))
    }

    func cancel() {
        if let job, job.cancellable { engine.cancelHome(job.id) }
    }

    func close() {
        saving = false
        recordReply = nil
        task?.cancel()
        libraryTask?.cancel()
        overviewTask?.cancel()
        dropTask?.cancel()
        pendingEdits.removeAll()
        pendingLibraryFiles.removeAll()
        Task { [engine] in await engine.closeHome() }
    }

    /// Ibis uses another library now, and this store shows it in place of `earlier`, on the same page.
    func replace(_ earlier: HomeStore) {
        aiAdditions = earlier.aiAdditions
        draft = earlier.draft
        styles = earlier.styles
        shortcuts = earlier.shortcuts
        libraryFilters.sort = earlier.libraryFilters.sort
        if earlier.section == .thisDocument, let document = earlier.document {
            open(URL(fileURLWithPath: document.path))
        } else {
            switch earlier.libraryFilters.list {
            case .citedIn, .collection: break
            default: libraryFilters.list = earlier.libraryFilters.list
            }
            section = earlier.section
        }
        if earlier.showingSheet || earlier.pendingShare != nil || !earlier.pendingLibraryFiles.isEmpty {
            Self.sayLibrarySwitched()
        }
        earlier.retire()
    }

    static func sayLibrarySwitched() {
        NoticeHUD.shared.show(SettingsDeclaration.text("home-library-switched"))
    }

    /// `busy` stays on from here, so no open dialog, file panel or late answer can change the library that was left.
    private func retire() {
        retired = true
        // A drag provider or save panel can outlive the window. Retire
        // its sheet identity before a late request can hand off a file.
        cardReport = nil
        pendingShare = nil
        card = nil
        receipt = nil
        window = nil
        openPreview = nil
        openQuote = nil
        useLibrary = { _ in }
        dropTask?.cancel()
        guard !busy else {
            if let job { engine.cancelHome(job.id, switched: true) }
            return
        }
        busy = true
        close()
    }

    func refresh() {
        guard section == .library else { return }
        messages[.library] = nil
        closedProblem = nil
        readOverview()
    }

    private func refreshLibrary() {
        if section == .library { readOverview() }
    }

    func hideHistory() {
        guard library?.lists.contains(where: { $0.id == .cited && $0.count > 0 }) == true else { return }
        updateCited()
    }

    func updateCited() {
        if section == .library { readLibrary() }
    }

    @discardableResult
    func open(_ url: URL, checkOnline: Bool = false) -> Bool {
        guard url.isFileURL else { return false }
        leaveLibraryCheck()
        if busy {
            pendingDocument = (url, checkOnline)
        } else {
            // Keep the previous page until the engine has opened a document.
            if document != nil { section = .thisDocument }
            run(checkOnline ? .chooseDocument(path: url.path) : .openDocument(path: url.path),
                in: .thisDocument, checkOnlineAfterChoosing: checkOnline)
        }
        return true
    }

    func drop(_ urls: [URL], on row: HomeLibraryRow? = nil) {
        // Keep the row under the pointer, even if the list or selection changes.
        let page = section
        guard !retired else { return }
        dropTask = Task {
            do {
                let dropped = try await engine.dropped(urls, on: page == .library ? .library : .window)
                guard !Task.isCancelled, !retired else { return }
                switch dropped {
                case let .`import`(paths):
                    if let row, row.canAttach, paths.count == 1, let path = paths.first,
                       URL(fileURLWithPath: path).pathExtension.lowercased() == "pdf" {
                        queueFiles(attachment(path, to: row))
                    } else {
                        queueFiles(.dropFiles(paths: paths))
                    }
                case let .openDocument(path): open(URL(fileURLWithPath: path))
                case let .lookUpPdf(path): dropPDF(path)
                case let .refused(text): messages[page] = text
                case .openLibrary: throw LinkError.invalidFrame
                }
            } catch { if !Task.isCancelled { messages[page] = problem(error) } }
        }
    }

    func chooseLibraryFiles(folder: Bool = false) {
        chooseIntakeFiles(folder: folder) { [weak self] in self?.importLibraryFiles($0) }
    }

    func chooseIntakeFiles(folder: Bool = false, _ picked: @escaping ([URL]) -> Void) {
        guard let window, library != nil, !busy else { return }
        let panel = NSOpenPanel()
        panel.prompt = folder ? SettingsDeclaration.text("intake-folder") : SettingsDeclaration.text("home-local-import")
        panel.canChooseDirectories = folder
        panel.canChooseFiles = !folder
        if !folder {
            panel.allowedContentTypes = UTType.fileTypes(for: model?.libraryImportExtensions ?? [])
        }
        panel.allowsMultipleSelection = true
        panel.beginSheetModal(for: window.attachedSheet ?? window) { result in
            if result == .OK { picked(panel.urls) }
        }
    }

    private func importLibraryFiles(_ urls: [URL]) {
        let paths = urls.filter(\.isFileURL).map(\.path)
        guard !paths.isEmpty else { return }
        queueFiles(.readIntake(paths: paths, text: ""))
    }

    func queueFiles(_ change: HomeLibraryChange) {
        pendingLibraryFiles.append(change)
        resumeFiles()
    }

    func resumeFiles() {
        guard !busy, !showingSheet, !pendingLibraryFiles.isEmpty else { return }
        changeLibrary(pendingLibraryFiles.removeFirst())
    }

    /// Ask for one file, in front of the open sheet.
    func chooseFile(extensions: [String], picked: @escaping (String) -> Void) {
        guard let window, !busy else { return }
        let panel = NSOpenPanel()
        panel.allowedContentTypes = UTType.fileTypes(for: extensions)
        panel.beginSheetModal(for: window.attachedSheet ?? window) { result in
            if result == .OK, let file = panel.url { picked(file.path) }
        }
    }

    private var pendingEdits: [HomeWork] = []

    private var editingCard = false
    var preparingCard: Bool {
        if editingCard { return true }
        if case .card = job?.result { return job?.running == true && job?.cancellable == true }
        return false
    }

    /// A press confirms exactly this revision. An edit can overtake a lookup.
    func answer(_ act: CardAct, typed: [String: String] = [:], revision: UInt64) {
        guard let card else { return }
        if case .press = act {
            guard card.revision == revision, !busy else { return }
        } else if card.base != revision { return }
        let work = HomeWork.card(act: act, revision: revision, typed: typed.map { CardTyped(row: $0.key, text: $0.value) })
        if busy {
            guard preparingCard else { return }
            if case .press = act { return }
            pendingEdits.append(work)
            cancel()
        } else {
            run(work, in: .library)
        }
    }

    private var recordReply: ((RecordForm?) -> Void)?

    func recordForm(draft: RecordDraft?) async throws -> RecordForm {
        try await engine.requestHomeRecord(.init(draft: draft, language: PickerWords.language))
    }

    func saveRecord(_ draft: RecordDraft, library: LibraryId?, reply: @escaping (RecordForm?) -> Void) {
        guard !busy else { return }
        recordReply = reply
        changeLibrary(.save(draft: draft, library: library))
    }

    func changeLibrary(_ change: HomeLibraryChange) {
        run(.libraryChange(change: change), in: .library)
    }

    struct LibraryFilters: Equatable {
        var list: HomeLibraryListId?
        var source: String?
        var year: String?
        var pdf: HomeLibraryPdf?
        var query = ""
        var sort: HomeLibrarySort?

        func request(selected: ItemRef? = nil, offset: UInt64 = 0, revision: UInt64? = nil) -> HomeLibraryQuery {
            HomeLibraryQuery(list: list, offset: offset, pdf: pdf, query: query, revision: revision, selected: selected, sort: sort,
                             source: source, year: year)
        }
    }

    func setLibraryFilter<Value>(_ key: WritableKeyPath<LibraryFilters, Value>, to value: Value) {
        if (key as AnyKeyPath) != \LibraryFilters.sort { resetSelection() }
        libraryFilters[keyPath: key] = value
        readLibrary()
    }

    private func resetSelection() {
        chosen = []
        libraryPane = nil
        libraryCard = nil
    }

    func clearFilters() {
        resetSelection()
        libraryFilters = LibraryFilters()
        readLibrary()
    }

    var selectedItems: [ItemRef] { chosen.sorted { $0.key < $1.key } }

    func selectLibraryItems(_ selection: Set<ItemRef>) {
        // A click is newer than a Select All still on its way.
        if selectingAll {
            libraryTask?.cancel()
            selectingAll = false
            libraryLoading = false
        }
        guard selection != chosen else { return }
        chosen = selection
        if librarySelection == nil { libraryPane = nil }
        if librarySelection != nil { readLibrary(.details) }
    }

    /// The reference's details stand beside the list only while they are wanted.
    func toggleReferencePane() {
        libraryPane = libraryPane == nil && librarySelection != nil ? .reference : nil
    }

    func openReferencePane(_ item: ItemRef) {
        selectLibraryItems([item])
        libraryPane = .reference
    }

    /// The app this list was cited into, so a copy takes the shape it takes there.
    var listApp: String? { library?.lists.first { $0.id == libraryFilters.list }?.app }

    private func attachment(_ path: String, to row: HomeLibraryRow) -> HomeLibraryChange {
        .attachPdf(author: row.author, item: row.item, path: path, title: row.title, year: row.year)
    }

    func attachPdf(to row: HomeLibraryRow) {
        guard let window, let library, !busy else { return }
        let panel = NSOpenPanel()
        panel.message = library.attachPdf
        panel.allowedContentTypes = [.pdf]
        panel.beginSheetModal(for: window.attachedSheet ?? window) { [weak self] result in
            guard result == .OK, let url = panel.url, let self else { return }
            changeLibrary(attachment(url.path, to: row))
        }
    }

    func show(_ offer: AbilityOffer) {
        guard !busy else { return }
        libraryCard = nil
        messages[.library] = nil
        libraryPane = .card
        run(.ability(id: offer.id, items: []), in: .library)
    }

    /// Most of these answer with a card, so no sheet opens before the answer.
    func start(_ offer: AbilityOffer, on items: [ItemRef]) {
        guard !busy else { return }
        messages[.library] = nil
        run(.ability(id: offer.id, items: items), in: .library)
    }

    func selectAllLibraryItems() { readLibrary(.all) }

    func moreLibraryItems() {
        guard !libraryLoading, let library, libraryRows.count < library.total else { return }
        readLibrary(.more)
    }

    private enum LibraryRead { case refresh, more, all, details }

    private func readLibrary(_ read: LibraryRead = .refresh, preservingRows: Bool = false) {
        guard model != nil, !retired else { return }
        libraryTask?.cancel()
        let filters = libraryFilters
        let selected = librarySelection
        let wanted = chosen
        let more = read == .more
        let all = read == .all
        // Selection details and positions are independent of the requested page.
        // Ask past the end to avoid fetching rows the list already has.
        let offset: UInt64 = switch read {
        case .details: library?.total ?? 0
        case .more: UInt64(libraryRows.count)
        default: 0
        }
        let query = filters.request(selected: selected, offset: offset)
        libraryLoading = true
        selectingAll = all
        libraryTask = Task { [weak self, engine] in
            do {
                let result = try await engine.requestHomeBrowse(.init(language: PickerWords.language, query: query, selectAll: all, selection: more ? nil : Array(wanted)))
                try Task.checkCancellation()
                let current = self?.library
                if (more || read == .details), result.query.revision != current?.query.revision {
                    self?.readLibrary()
                    return
                }
                if read == .details {
                    guard let self else { return }
                    guard let previous = current?.query, let selected, result.selected?.item == selected,
                          previous == filters.request(selected: previous.selected, offset: previous.offset, revision: previous.revision),
                          result.total == current?.total,
                          let at = result.positions.first, at < UInt64(libraryRows.count),
                          libraryRows[Int(at)].item == selected else {
                        readLibrary()
                        return
                    }
                    library = result
                    libraryReadError = nil
                    libraryLoading = false
                    return
                }
                // A revision pins the entire ordered result, including PDF matches.
                if more {
                    guard let self else { return }
                    guard result.query.offset == UInt64(libraryRows.count) else { readLibrary(); return }
                    libraryRows.append(contentsOf: result.rows)
                    library = result
                    libraryReadError = nil
                    libraryLoading = false
                    return
                }
                var rows = result.rows
                if preservingRows, let self, result.query.revision == current?.query.revision,
                   result.total == current?.total {
                    rows.append(contentsOf: libraryRows.dropFirst(rows.count))
                }
                let end = result.positions.last.map { Int($0) + 1 } ?? 0
                while rows.count < min(Int(result.total), end) {
                    let next = filters.request(selected: selected, offset: UInt64(rows.count))
                    let page = try await engine.requestHomeBrowse(.init(language: PickerWords.language, query: next, selectAll: nil, selection: nil))
                    try Task.checkCancellation()
                    guard page.query.revision == result.query.revision else {
                        self?.readLibrary()
                        return
                    }
                    guard !page.rows.isEmpty else { break }
                    rows.append(contentsOf: page.rows)
                }
                guard let self else { return }
                guard zip(result.positions, result.selection).allSatisfy({ i, id in
                    i < UInt64(rows.count) && rows[Int(i)].item == id
                }) else { throw CocoaError(.fileReadUnknown) }
                libraryRows = rows
                library = result
                if chosen == wanted {
                    chosen = Set(result.selection)
                    if librarySelection == nil && libraryPane == .reference { libraryPane = nil }
                }
                libraryReadError = nil
                libraryLoading = false
                selectingAll = false
            } catch {
                guard !Task.isCancelled, let self else { return }
                libraryReadError = problem(error)
                libraryLoading = false
                selectingAll = false
            }
        }
    }

    func chooseDocument() {
        guard let window, let model, !busy else { return }
        let panel = NSOpenPanel()
        panel.prompt = SettingsDeclaration.text("home-choose-document")
        panel.allowedContentTypes = UTType.fileTypes(for: model.documentExtensions)
        panel.beginSheetModal(for: window) { [weak self] result in
            guard result == .OK, let url = panel.url else { return }
            self?.open(url)
        }
    }

    func finishDocument(_ file: HomeSave) {
        guard let document else { return }
        save(name: file.basename, ext: file.extension) { [style] in
            .finishDocument(destination: $0, path: document.path, replace: $1, style: style?.id)
        }
    }

    func exportDocument(_ choice: HomeExport) {
        guard let document else { return }
        save(name: choice.file.basename, ext: choice.file.extension) { [style] in
            .exportDocument(destination: $0, format: choice.format, path: document.path, replace: $1, style: style?.id)
        }
    }

    func acceptsList(_ items: [ItemRef]) -> Bool {
        guard items.isEmpty, let limit = library?.limit else { return true }
        libraryNotice = LibraryNotice(text: limit, problem: true)
        return false
    }

    func exportReferences(_ items: [ItemRef], choice: HomeExport) {
        guard acceptsList(items) else { return }
        let view = items.isEmpty ? library?.query : nil
        save(name: choice.file.basename, ext: choice.file.extension) { [style] in
            .exportReferences(destination: $0, format: choice.format, items: items, replace: $1, style: style?.id, view: view)
        }
    }

    func copy(_ items: [ItemRef], app: String?) {
        guard !busy else { return }
        copyToken = ibis_native_begin(false)
        run(.copyCitation(app: app, items: items))
    }

    func renderBibliography(_ items: [ItemRef], style: String? = nil, copy: Bool = false) {
        guard !busy else { return }
        if !copy { bibliographies[section] = nil }
        let view = items.isEmpty && section == .library ? library?.query : nil
        guard !items.isEmpty || (view != nil && acceptsList(items)) else { return }
        copyBibliographyOnReply = copy
        if copy { copyToken = ibis_native_begin(false) }
        run(.reviewBibliography(items: items, style: style, view: view))
    }

    func copyBibliography() {
        guard let bibliography else {
            renderBibliography(shownItems, style: style?.id, copy: true)
            return
        }
        let token = ibis_native_begin(false)
        let copied = write(bibliography.text, html: bibliography.html, rtf: bibliography.rtf, token: token)
        if copied {
            NoticeHUD.shared.show(PickerWords.text(.bibliographyCopied), kind: .copy)
        } else { messages[section] = PickerWords.text(.requestFailed) }
    }

    private func renderShownBibliography() {
        bibliographies[section] = nil
        if section == .thisDocument, !shownItems.isEmpty { renderBibliography(shownItems, style: style?.id) }
    }

    // MARK: Review Changes

    /// A new window has no model yet. Use the action offered by its first fresh overview.
    func checkLibraryFromPicker() {
        showLibraryCheck()
        pendingLibraryCheck = true
        if section != .library { select(.library) }
        else if !busy { readOverview(preservingRows: true) }
    }

    func showLibraryCheck() {
        if !showingLibraryCheck { checkReturnsToSearch = librarySearch?.hasFocus == true }
        showingLibraryCheck = true
    }

    func leaveLibraryCheck(restoreFocus: Bool = false) {
        pendingLibraryCheck = false
        guard showingLibraryCheck else { return }
        showingLibraryCheck = false
        if !saving, reviewing?.fromLibraryCheck == true { reviewing = nil }
        if restoreFocus {
            if checkReturnsToSearch { librarySearchRequest += 1 }
            else { libraryFocusRequest += 1 }
        }
    }

    /// Reads the Library page beside any job, so it never holds up what the person does next.
    /// While Zotero is still being read, the page shows what was last known and asks again.
    func readOverview(preservingRows: Bool = false) {
        guard model != nil, !retired else { return }
        overviewTask?.cancel()
        let source = libraryFile
        overviewTask = Task { [weak self, engine] in
            do {
                var again = false
                while true {
                    let result = try await engine.requestHomeOverview(.init(
                        again: again, language: PickerWords.language, libraryFile: source?.path))
                    guard !Task.isCancelled, let self, libraryFile == source else { return }
                    if overview?.path != result.path || overview?.name != result.name || result.problem != nil {
                        let hadReport = reports[.library] != nil
                        reports[.library] = nil
                        if reviewing?.fromLibraryCheck == true { reviewing = nil }
                        if hadReport, !busy, !pendingLibraryCheck { leaveLibraryCheck(restoreFocus: true) }
                    }
                    overview = result
                    libraryBasis = result.basis
                    if !busy, let pendingShare {
                        self.pendingShare = nil
                        share(pendingShare.references, asDraft: pendingShare.draft)
                    }
                    if pendingLibraryCheck, !busy, result.readAgainMs == nil {
                        pendingLibraryCheck = false
                        if let check = result.actions.first(where: { $0.isLibraryReport }) {
                            perform(check)
                        } else {
                            messages[.library] = PickerWords.text(.requestFailed)
                        }
                    }
                    // The rows come from what this just read, so they are asked for after it.
                    if section == .library, !again || result.rowsChanged {
                        readLibrary(preservingRows: preservingRows)
                    }
                    guard let wait = result.readAgainMs else { return }
                    again = true
                    try await Task.sleep(for: .milliseconds(wait))
                }
            } catch {
                guard !Task.isCancelled, let self, libraryFile == source else { return }
                overview = nil
                pendingLibraryCheck = false
                pendingShare = nil
                reports[.library] = nil
                if reviewing?.fromLibraryCheck == true { reviewing = nil }
                messages[.library] = problem(error)
            }
        }
    }

    /// Only a batch opens a sheet. A no-op leaves no pending confirmation.
    func preview(in destination: HomeSection? = nil, finding: Int? = nil, recheck: String? = nil, _ offer: HomeOffer) {
        guard !busy else { return }
        let destination = destination ?? section
        let fromLibraryCheck = destination == .library && showingLibraryCheck
        reviewing = nil
        busy = true
        messages[destination] = nil
        if destination == .library { libraryNotice = nil }
        Task {
            defer { end(section: destination) }
            do {
                switch try await engine.requestBibRun(.offered(apply: nil, offer: offer)) {
                case let .preview(apply, changes):
                    guard section == destination,
                          !fromLibraryCheck || (showingLibraryCheck && reports[.library] != nil) else { return }
                    switch changes.presentation {
                    case .unchanged:
                        if destination == .library { libraryNotice = LibraryNotice(text: changes.summary) }
                        else { messages[destination] = changes.summary }
                    case .inline, .diff, .batch:
                        reviewing = ChangeReview(changes: changes, section: destination, finding: finding,
                                                 fromLibraryCheck: fromLibraryCheck,
                                                 apply: apply, recheck: recheck)
                    }
                case let .refused(message): messages[destination] = message
                default: break
                }
            } catch {
                messages[destination] = problem(error)
                // The library's tools may no longer be on offer: read them again.
                if recheck == nil { readOverview() }
            }
        }
    }

    func perform(_ action: HomeAction, finding: Int? = nil) {
        guard !busy else { return }
        if let finding {
            guard let findings = reports[section]?.findings, findings.indices.contains(finding),
                  findings[finding].action == action else { return }
        }
        switch action.target {
        case let .saveRevision(file, offer):
            let pressed = basis(.library)
            chooseSaveDestination(name: file.basename, ext: file.extension) { [weak self] url, _ in
                self?.run(.saveRevision(destination: url.path, offer: offer), in: .library, on: pressed)
            }
        case let .run(clearsReport, offer):
            if clearsReport { clearDocumentReport() }
            run(.offered(offer: offer))
        case let .change(offer, recheck):
            preview(finding: finding, recheck: recheck, offer)
        case let .openDocument(path):
            openDocument(path)
        case let .reveal(path):
            reveal(path)
        case let .openLink(url):
            guard let destination = URL(string: url), NSWorkspace.shared.open(destination) else {
                messages[section] = PickerWords.text(.requestFailed)
                return
            }
        case let .checkDocument(path):
            run(.checkDocument(path: path))
        case let .withFile(extensions, offer, path):
            guard let window else { return }
            let panel = NSOpenPanel()
            panel.message = action.help
            panel.allowedContentTypes = UTType.fileTypes(for: extensions)
            panel.beginSheetModal(for: window) { [weak self] result in
                guard let self, result == .OK, let file = panel.url, self.document?.path == path else { return }
                guard !self.busy else { return }
                self.clearDocumentReport()
                self.run(.answered(offer: offer, values: [RecordValue(id: "file", value: file.path)]), in: .thisDocument)
            }
        case let .copyText(message, text):
            messages[section] = write(text, html: nil, rtf: nil, token: ibis_native_begin(false))
                ? message : PickerWords.text(.requestFailed)
        case let .merge(extensions):
            chooseFile(extensions: extensions) { [weak self] in self?.changeLibrary(.readMerge(path: $0)) }
        case let .openReference(item): openReference(item)
        case let .libraryReport(offer):
            if section != .library { select(.library) }
            showLibraryCheck()
            pendingLibraryCheck = false
            reports[.library] = nil
            reviewing = nil
            run(.offered(offer: offer), in: .library)
        }
    }

    func cancelReview(_ review: ChangeReview) {
        guard !busy, reviewing?.id == review.id else { return }
        reviewing = nil
        readSavedDocument()
    }

    func applyReview(_ review: ChangeReview) {
        guard !busy, !retired, reviewing?.id == review.id, review.section == section,
              !review.fromLibraryCheck || (showingLibraryCheck && reports[.library] != nil) else { return }
        busy = true
        startSaving()
        Task {
            var recheck: String?
            do {
                switch try await engine.requestBibRun(review.apply) {
                case let .applied(changes, undo):
                    unsaved = false
                    reviewing = nil
                    if review.fromLibraryCheck {
                        reports[.library] = nil
                        leaveLibraryCheck(restoreFocus: true)
                    }
                    if let path = review.recheck {
                        receipt = undo.map { ChangeReceipt(text: "\(URL(fileURLWithPath: changes.file).lastPathComponent) · \(changes.summary)",
                                                           document: path, undo: .bibliography($0)) }
                    } else {
                        let result = [SettingsDeclaration.text("home-applied"), changes.summary].compactMap { $0 }.joined(separator: " ")
                        var notice = LibraryNotice(text: result, file: changes.file)
                        if case let .undo(_, token) = undo { notice.change = token }
                        libraryNotice = notice
                    }
                    recheck = review.recheck
                    if recheck == nil, let file = libraryFile { useLibrary(file) }
                case let .refused(message):
                    reviewing = nil
                    messages[review.section] = message
                default: reviewing = nil
                }
            } catch {
                reviewing = nil
                messages[review.section] = problem(error)
            }
            endBib(in: review.section, recheck: recheck)
        }
    }

    private func endBib(in destination: HomeSection, recheck: String?) {
        // An unsuccessful recheck must not leave the previous Add available.
        if let recheck, document?.path == recheck, pendingDocument == nil, !retired {
            reports[.thisDocument] = nil
            busy = false
            saving = false
            run(.recheckDocument(path: recheck), in: .thisDocument)
        } else {
            end(section: destination)
            if section == .library { readOverview() }
        }
    }

    func undoReceipt() {
        guard let receipt, !busy else { return }
        reviewing = nil
        switch receipt.undo {
        case let .manuscript(token):
            run(.undoRename(change: token), in: .thisDocument)
        case let .bibliography(change):
            let destination = HomeSection.thisDocument
            busy = true
            startSaving()
            Task {
                var recheck: String?
                do {
                    switch try await engine.requestBibRun(change) {
                    // Refused or unanswered, Undo stays for another try.
                    case let .undone(message):
                        unsaved = false
                        self.receipt = nil
                        messages[destination] = message
                        recheck = receipt.document
                    case let .refused(message): messages[destination] = message
                    default: break
                    }
                } catch { messages[destination] = problem(error) }
                endBib(in: destination, recheck: recheck)
            }
        }
    }

    func dismissReceipt() { receipt = nil }

    func openReference(_ item: ItemRef) { run(.openReference(item: item)) }

    func openAddReference(_ input: String = "") {
        guard !showingSheet else { return }
        select(.library)
        referenceInput = input
        addingReference = true
    }

    func pasteIntake() -> Bool {
        guard section == .library, !busy else { return false }
        let board = NSPasteboard.general
        if let files = board.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL],
           !files.isEmpty {
            importLibraryFiles(files)
        } else if let text = board.string(forType: .string), !text.isEmpty {
            queueFiles(.readIntake(paths: [], text: text))
        } else { return false }
        return true
    }

    func citationStyles(matching query: String) async throws -> [SettingsCatalogueOption] {
        if query.isEmpty, let model { return model.styles }
        return try await engine.citationFormats(matching: query)
    }

    func openDocument(_ path: String) {
        guard !path.isEmpty else { return }
        if !NSWorkspace.shared.open(URL(fileURLWithPath: path)) {
            messages[section] = PickerWords.text(.requestFailed)
        }
    }

    func reveal(_ path: String) {
        guard !path.isEmpty else { return }
        NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
    }

    /// What a page was drawn from. The engine refuses a job once another library
    /// or a newer check has taken its place.
    private func basis(_ section: HomeSection) -> HomeBasis? {
        switch section {
        case .library: libraryBasis
        case .thisDocument: reports[.thisDocument]?.tools?.basis
        }
    }

    /// `on` is the page as it was at the press, for work that waited for a file panel.
    func run(_ work: HomeWork, in section: HomeSection? = nil, on pressed: HomeBasis? = nil,
             checkOnlineAfterChoosing: Bool = false) {
        guard !busy else { return }
        let destination = section ?? self.section
        let basis = pressed ?? self.basis(destination)
        reviewing = nil
        busy = true
        job = nil
        if destination == .library { libraryNotice = nil }
        // Dismissing a previous refusal must not hide the next one.
        if case .libraryChange = work { closedProblem = nil }
        messages[destination] = nil
        switch work {
        case .card(.choose, _, _), .card(.set, _, _):
            cardReport = nil
            editingCard = true
        default: editingCard = false
        }
        switch work {
        case .libraryChange(.readIntake), .libraryChange(.readMerge): break
        case .libraryChange, .card(.press, _, _), .undoRename: startSaving()
        default: break
        }
        switch work {
        case .checkDocumentLocal: refreshing = true
        case .checkDocument, .recheckDocument, .undoRename: clearDocumentReport()
        case .finishDocument, .exportDocument, .exportReferences, .saveRevision, .card(act: .press, revision: _, typed: _): savedFiles[destination] = nil
        default: break
        }
        let source = libraryFile
        task = Task { [weak self, startHome] in
            do {
                let request = HomeStartRequest(basis: basis, language: PickerWords.language,
                                               libraryFile: source?.path, work: work)
                for try await answer in try await startHome(request) {
                    try Task.checkCancellation()
                    if let opened = answer.openedDocument, self?.job?.openedDocument == nil {
                        if destination == .thisDocument { self?.section = .thisDocument }
                        self?.setDocument(opened)
                    }
                    if !answer.running {
                        if case let .delivery(action, payload, title) = answer.result, let self {
                            guard case let .card(.press(role, _), revision, _) = work,
                                  let card, card.revision == revision,
                                  let button = card.buttons.first(where: { $0.role == role }) else { throw LinkError.changed }
                            let close = try await deliver(action, payload, title: title, label: button.label, revision: revision)
                            if close { self.card = nil; cardReport = nil; unsaved = false }
                            end(section: destination)
                            return
                        }
                        self?.complete(answer, work: work, section: destination,
                                       checkOnlineAfterChoosing: checkOnlineAfterChoosing)
                        return
                    }
                    self?.job = answer
                    // The library was switched before the engine had answered.
                    if let self, self.retired { self.engine.cancelHome(answer.id, switched: true) }
                    if case let .card(next) = answer.result, answer.cancellable,
                       self?.card?.base == next.base { self?.card = next }
                }
                throw LinkError.changed
            } catch {
                guard !Task.isCancelled, let self else { return }
                guard !retired else {
                    Self.sayLibrarySwitched()
                    return close()
                }
                if case let .card(.press(button, _), revision, _) = work,
                   let card, card.revision == revision,
                   let lost = card.buttons.first(where: { $0.role == button })?.lost {
                    self.card = nil
                    messages[destination] = lost
                    readLibrary()
                    if self.section != destination { messages[self.section] = lost }
                    NoticeHUD.announce(lost)
                } else { messages[destination] = problem(error) }
                if destination == .thisDocument, document == nil { messages[self.section] = messages[destination] }
                end(section: destination)
                if case .libraryChange = work { readOverview() }
            }
        }
    }

    private func complete(_ answer: HomeJobState, work: HomeWork, section destination: HomeSection,
                          checkOnlineAfterChoosing: Bool) {
        guard !retired else {
            // The window shows another library. What was written before the switch is said, and else why it ended.
            switch answer.result {
            case let .report(report): NoticeHUD.shared.show(report.message)
            case let .libraryChanged(_, message, _, _): NoticeHUD.shared.show(message)
            // The new page reads the document again by itself.
            default: if !refreshing { Self.sayLibrarySwitched() }
            }
            return close()
        }
        if !pendingEdits.isEmpty { return end(section: destination) }
        guard let result = answer.result else {
            messages[destination] = answer.status
            if destination == .thisDocument, document == nil { messages[section] = answer.status }
            end(section: destination)
            // Browse alone reads the previous snapshot. Another app may have
            // saved since the last overview, which can itself cause a refusal.
            if case .libraryChange = work { readOverview() }
            return
        }
        switch result {
        case .recordProblems, .card: break
        default: unsaved = false
        }
        switch result {
        case let .document(next):
            if destination == .thisDocument { section = .thisDocument }
            setDocument(next)
        case let .report(report):
            if case let .card(.press(role, _), revision, _) = work, card?.revision == revision,
               card?.buttons.first(where: { $0.role == role })?.lost != nil {
                cardReport = report
                card = report.card
                if card == nil { messages[section] = report.message }
                NoticeHUD.announce(report.message)
                end(section: destination)
                return
            }
            switch work {
            case .finishDocument, .exportDocument, .exportReferences, .saveRevision, .card(act: .press, revision: _, typed: _):
                if destination == .library {
                    let text = ([report.message] + report.findings.map(\.text)).joined(separator: " ")
                    libraryNotice = LibraryNotice(text: text, file: report.saved, problem: report.saved == nil || !report.findings.isEmpty)
                } else { savedFiles[destination] = report }
                end(section: destination)
                return
            default: break
            }
            if case .undoRename = work { receipt = nil }
            if let undo = report.undo, let document = document?.path {
                receipt = ChangeReceipt(text: undo.label, document: document, undo: .manuscript(undo.change))
            }
            let earlier = reports[destination]
            if destination == .thisDocument { reportCard = nil }
            reports[destination] = report
            // The new bibliography can fail or be cancelled. Never copy the
            // previous report's list, even if the same keys still resolve.
            bibliographies[destination] = nil
            if refreshing {
                // The chosen line stays chosen while it is still there.
                let chosen = evidence.flatMap { index in earlier?.findings.indices.contains(index) == true ? earlier?.findings[index] : nil }
                evidence = report.findings.firstIndex { $0.text == chosen?.text && $0.kind == chosen?.kind }
                if report.message != earlier?.message { NoticeHUD.announce(report.message) }
            } else if destination == .thisDocument { evidence = nil }
            if let tools = report.tools {
                if case .openDocument = work { remember(URL(fileURLWithPath: tools.path)) }
                pendingBibliography = (destination, tools.items)
            }
        case .delivery: messages[destination] = PickerWords.text(.requestFailed)
        case let .copied(html, message, rtf, text):
            if write(text, html: html, rtf: rtf, token: copyToken) {
                if destination == .library { libraryNotice = LibraryNotice(text: message) }
                else { messages[destination] = message }
            } else { messages[destination] = PickerWords.text(.requestFailed) }
        case let .bibliography(html, rtf, text):
            if copyBibliographyOnReply {
                if write(text, html: html, rtf: rtf, token: copyToken) {
                    if destination == .library {
                        libraryNotice = LibraryNotice(text: PickerWords.text(.bibliographyCopied))
                    } else { NoticeHUD.shared.show(PickerWords.text(.bibliographyCopied), kind: .copy) }
                } else { messages[destination] = PickerWords.text(.requestFailed) }
            } else {
                bibliographies[destination] = Bibliography(text: text, html: html, rtf: rtf)
            }
        case let .open(uri):
            if let url = URL(string: uri), NSWorkspace.shared.open(url) {}
            else { messages[destination] = PickerWords.text(.requestFailed) }
        case let .card(next):
            if destination == .thisDocument {
                reportCard = next
            } else {
                messages[.library] = nil
                addingReference = false
                card = next
            }
        case let .page(next):
            if case let .ability(_, items) = work, !items.isEmpty { libraryPane = .card }
            if libraryPane == .card { libraryCard = next }
        case let .read(item): openPreview?(item)
        case let .recordProblems(form):
            recordReply?(form)
        case let .libraryChanged(items, message, problem, undo):
            card = nil
            messages[.library] = nil
            reports[.library] = nil
            leaveLibraryCheck()
            addingReference = false
            recordReply?(nil)
            if !items.isEmpty {
                chosen = Set(items)
                if librarySelection == nil { libraryPane = nil }
            }
            libraryNotice = LibraryNotice(text: message, change: undo?.change, problem: problem)
            readOverview()
        }
        if destination == .library, case .offered = work, case let .report(report) = result {
            readOverview(preservingRows: true)
            messages[destination] = nil
            end(section: destination, reviewing: showingLibraryCheck ? report : nil)
            return
        }
        let refreshed = refreshing
        end(section: destination)
        if checkOnlineAfterChoosing, case let .document(next) = result {
            run(.checkDocument(path: next.path), in: destination)
        } else if let pending = pendingBibliography.take(), !busy, !pending.items.isEmpty {
            copyBibliographyOnReply = false
            refreshing = refreshed
            run(.reviewBibliography(items: pending.items, style: styles[pending.section]?.id, view: nil), in: pending.section)
        } else if overview == nil {
            // A check, a tidy or a new library changes what the Library page says.
            readOverview()
        }
    }

    func cardProblem(_ message: String, revision: UInt64) {
        guard card?.revision == revision else { return }
        messages[.library] = message
        NoticeHUD.announce(message)
    }

    func write(_ text: String, html: String?, rtf: String?, token: UInt32) -> Bool {
        withUtf8(text) { text in withUtf8(html) { html in withUtf8(rtf) { rtf in
            ibis_native_write(token, text, html, rtf, false, false) != 0
        } } }
    }

    private func startSaving() {
        saving = true
        unsaved = true
    }

    private func end(section destination: HomeSection, reviewing report: HomeReport? = nil) {
        saving = false
        recordReply = nil
        guard !retired else { return close() }
        busy = false
        editingCard = false
        refreshing = false
        job = nil
        task = nil
        if !pendingEdits.isEmpty {
            run(pendingEdits.removeFirst(), in: .library)
        } else if let fixes = report?.fixes {
            preview(in: destination, fixes)
        } else if let pendingShare, !showingSheet {
            self.pendingShare = nil
            share(pendingShare.references, asDraft: pendingShare.draft)
        } else if let pendingDocument {
            self.pendingDocument = nil
            open(pendingDocument.url, checkOnline: pendingDocument.checkOnline)
        } else if !pendingLibraryFiles.isEmpty {
            resumeFiles()
        } else if pendingLibraryCheck || section != destination {
            refresh()
        } else {
            readSavedDocument()
        }
    }

    private func save(name: String, ext: String?, work: @escaping (String, Bool) -> HomeWork) {
        let section = self.section
        let pressed = basis(section)
        chooseSaveDestination(name: name, ext: ext, canReplace: true) { [weak self] url, replace in
            self?.run(work(url.path, replace), in: section, on: pressed)
        }
    }

    func chooseSaveDestination(name: String, ext: String?, canReplace: Bool = false, save: @escaping (URL, Bool) -> Void) {
        guard let window, !busy else { return }
        let panel = NSSavePanel()
        let confirmation = SaveConfirmation(replace: canReplace)
        panel.delegate = confirmation
        panel.offer(ext.map { name + "." + $0 } ?? name, ext: ext)
        panel.beginSheetModal(for: window.attachedSheet ?? window) { result in
            if result == .OK, let url = panel.url { save(url, confirmation.confirmed(url)) }
        }
    }

    // MARK: Recent documents

    private func setDocument(_ document: HomeDocument) {
        if let path = receipt?.document, path != document.path { receipt = nil }
        if self.document?.path != document.path { styles[.thisDocument] = nil }
        self.document = document
        clearDocumentReport()
    }

    private func clearDocumentReport() {
        evidence = nil
        reports[.thisDocument] = nil
        bibliographies[.thisDocument] = nil
        savedFiles[.thisDocument] = nil
    }

    /// The system's recent documents that the window can open.
    private static var useSystemHistory: Bool {
        let env = ProcessInfo.processInfo.environment
        return ReviewState.requested == nil && env["IBIS_CONFIG_DIR"] == nil && (env["IBIS_TEST_PROFILE"] ?? "0") == "0"
    }

    private static func persistentFile(_ url: URL) -> Bool {
        url.isFileURL && !url.standardizedFileURL.path.hasPrefix(FileManager.default.temporaryDirectory.standardizedFileURL.path + "/")
    }

    private static func recents() -> [URL] {
        useSystemHistory ? NSDocumentController.shared.recentDocumentURLs.filter { persistentFile($0) } : []
    }

    private func remember(_ url: URL) {
        noteRecentDocument(url)
        recentDocuments = [url] + recentDocuments.filter { $0.standardizedFileURL != url.standardizedFileURL }
    }

    private func problem(_ error: Error) -> String {
        (error as? LocalizedError)?.errorDescription ?? PickerWords.text(.requestFailed)
    }
}

extension HomeAction {
    var isLibraryReport: Bool {
        if case .libraryReport = target { return true }
        return false
    }
}
