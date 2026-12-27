import AppKit
import CIbisNative
import Combine
import UniformTypeIdentifiers

@MainActor
final class HomeStore: ObservableObject {
    var reviewSidebar: [PickerStore.Anchor: CGRect] = [:]
    var reviewSheet: [PickerStore.Anchor: CGRect] = [:]
    var didShowAction: ((HomeAction, @escaping () -> Void) -> Void)?
    @Published private(set) var model: HomeModel?
    @Published private(set) var section: HomeSection = .library
    @Published private(set) var document: HomeDocument?
    @Published private(set) var library: HomeLibraryView?
    @Published private(set) var libraryReadError: String?
    @Published private(set) var libraryFilters = LibraryFilters()
    @Published private(set) var librarySelection: ItemRef?
    @Published private(set) var libraryLoading = false
    /// Beside the list, or over it in a narrow window: one reference, or what Check Library found.
    enum LibraryPane { case reference, check }
    @Published var libraryPane: LibraryPane?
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
    @Published var addingReference = false
    @Published var referenceInput = ""
    @Published private(set) var intake: IntakeReview?
    @Published private(set) var merge: HomeMergeView?
    var showingMerge: Bool {
        get { merge != nil }
        set { if !newValue, !busy { merge = nil } }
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
    @Published var sharing = false {
        didSet {
            if !sharing {
                packSource = nil
                packTitle = nil
                clearShareReport()
            }
        }
    }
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
    @Published private(set) var packSource: HomePackSource?
    @Published private(set) var packTitle: String?
    @Published private(set) var reviewedPack: HomePack?
    @Published private(set) var packMessage: String?
    @Published private(set) var uploadReport: HomeReport?
    @Published private(set) var uploadMessage: String?
    @Published private var submittedUpload = false
    @Published var includeAttachments = false { didSet { clearShareReport() } }
    @Published var includeReferenceFiles = false { didSet { clearShareReport() } }
    @Published var numbered = false { didSet { clearShareReport() } }
    @Published var packStyle: SettingsCatalogueOption? { didSet { clearShareReport() } }
    @Published var packFolder = false { didSet { clearShareReport() } }

    private var pendingShare: (references: [ItemRef], draft: Bool)?

    /// A preview belongs to the tool section or the exact finding that requested it.
    struct ChangeReview: Identifiable {
        let id = UUID()
        let changes: ChangeSet
        let section: HomeSection
        let finding: Int?
        /// The request that makes exactly this change.
        let apply: HomeChange
        /// The document to check again once the change is made or undone.
        let recheck: String?
    }

    /// What the last applied change did, with its Undo.
    struct ChangeReceipt {
        let text: String
        enum Undo {
            case library(HomeLibraryUndo)
            case manuscript(HomeUndo)
            case bibliography(HomeChange, recheck: String?)
        }
        let undo: Undo

        var undoLabel: String? {
            if case let .library(change) = undo { return change.label }
            return nil
        }

        var document: String? {
            switch undo {
            case .library: nil
            case let .manuscript(change): change.path
            case let .bibliography(_, recheck): recheck
            }
        }
    }

    weak var window: NSWindow?
    var openPreview: ((ItemRef) -> Void)?
    let openPicker: () -> Void
    private let engine: EngineClient
    private let startHome: (HomeStartRequest) async throws -> EngineClient.HomeJobs
    private let noteRecentDocument: (URL) -> Void
    private let fileSharing = FileSharingPicker()
    private var useLibrary: (URL) -> Void
    private let dropPDF: (String) -> Void
    private(set) var libraryFile: URL?
    /// The window shows another library now. What is still running here finishes, and nothing else starts.
    private var retired = false
    private var draft: [ItemRef] = []
    private var task: Task<Void, Never>?
    private var pendingDocument: (url: URL, checkOnline: Bool)?
    private var copyToken: UInt32 = 0
    private var copyBibliographyOnReply = false
    private var pendingBibliography: (section: HomeSection, items: [ItemRef])?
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

    func recheck(_ path: String) { run(.checkDocument(path: path)) }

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
        if !busy { reviewing = nil }
        self.section = section
        if !busy { refresh() }
    }

    /// Show the Library with one of its lists alone.
    func show(_ list: HomeLibraryListId) {
        resetSelection()
        libraryFilters = LibraryFilters()
        libraryFilters.list = list
        if section != .library { select(.library) }
        readLibrary()
    }

    func select(index: Int) -> Bool {
        guard let sections = model?.sections, sections.indices.contains(index) else { return false }
        if sections[index].section == .thisDocument && document == nil { chooseDocument(); return true }
        select(sections[index].section)
        return true
    }

    func setDraft(_ items: [ItemRef]) { draft = items }

    func shareShown() {
        guard let words = model?.words else { return }
        switch section {
        case .thisDocument:
            guard let document, let source = reports[.thisDocument]?.tools?.pack else { return }
            beginShare(source, title: document.name)
        case .library:
            guard !libraryLoading, libraryReadError == nil else { return }
            share(chosen.isEmpty ? libraryRows.map(\.item) : selectedItems)
        }
    }

    func shareDraft(label: String) {
        guard !draft.isEmpty else { return }
        beginShare(.draft(items: draft), title: label)
    }

    func share(_ items: [ItemRef], asDraft: Bool = false) {
        guard !items.isEmpty else { return }
        guard let words = model?.words, !busy else { pendingShare = (items, asDraft); return }
        beginShare(asDraft ? .draft(items: items) : .selection(items: items),
                   title: asDraft ? words.currentDraft : words.chosenReferences)
    }

    private func beginShare(_ source: HomePackSource, title: String) {
        guard let model, !busy else { return }
        packSource = source
        if case .selection(let items) = source {
            packTitle = "\(title) (\(items.count))"
        } else {
            packTitle = title
        }
        includeAttachments = model.packDefaults.pdfs
        includeReferenceFiles = model.packDefaults.referenceFiles
        numbered = model.packDefaults.numbered
        packFolder = model.packDefaults.folder
        packStyle = style ?? model.styles.first { $0.id == model.packDefaults.style }
        clearShareReport()
        sharing = true
    }

    func cancel() {
        if let job, job.cancellable { engine.cancelHome(job.id) }
    }

    func close() {
        recordReply = nil
        task?.cancel()
        libraryTask?.cancel()
        overviewTask?.cancel()
        dropTask?.cancel()
        pendingLibraryFiles.removeAll()
        Task { [engine] in await engine.closeHome() }
    }

    /// Ibis uses another library now, and this store shows it in place of `earlier`, on the same page.
    func replace(_ earlier: HomeStore) {
        aiAdditions = earlier.aiAdditions
        draft = earlier.draft
        styles = earlier.styles
        if earlier.section == .thisDocument, let document = earlier.document {
            open(URL(fileURLWithPath: document.path))
        } else {
            libraryFilters.list = earlier.libraryFilters.list
            section = earlier.section
        }
        earlier.retire()
    }

    /// `busy` stays on from here, so no open dialog, file panel or late answer can change the library that was left.
    private func retire() {
        retired = true
        merge = nil
        receipt = nil
        window = nil
        openPreview = nil
        useLibrary = { _ in }
        dropTask?.cancel()
        guard !busy else { return }
        busy = true
        close()
    }

    func refresh() {
        switch section {
        case .library: refreshLibrary()
        case .thisDocument: break
        }
    }

    private func refreshLibrary() {
        if section == .library { readOverview() }
    }

    func hideHistory() {
        guard library?.lists.contains(where: { $0.id != .addedByAi && $0.count > 0 }) == true else { return }
        updateCited()
    }

    func updateCited() {
        if section == .library { readLibrary() }
    }

    @discardableResult
    func open(_ url: URL, checkOnline: Bool = false) -> Bool {
        guard url.isFileURL else { return false }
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

    func drop(_ urls: [URL]) {
        // The page at drop time decides, even when the engine answers later.
        let page = section
        dropTask = Task {
            do {
                let dropped = try await engine.dropped(urls, on: page == .library ? .library : .window)
                guard !Task.isCancelled else { return }
                switch dropped {
                case let .`import`(paths): queueFiles(.dropFiles(paths: paths))
                case let .openDocument(path): open(URL(fileURLWithPath: path))
                case let .lookUpPdf(path): dropPDF(path)
                case let .refused(text): messages[page] = text
                case .openLibrary: throw LinkError.invalidFrame
                }
            } catch { if !Task.isCancelled { messages[page] = problem(error) } }
        }
    }

    func chooseLibraryFiles() {
        chooseIntakeFiles { [weak self] in self?.importLibraryFiles($0) }
    }

    func chooseIntakeFiles(_ picked: @escaping ([URL]) -> Void) {
        guard let window, let words = library?.words, !busy else { return }
        let panel = NSOpenPanel()
        panel.prompt = words.importFiles
        panel.canChooseDirectories = true
        panel.allowedContentTypes = (model?.libraryImportExtensions ?? [])
            .compactMap { UTType(filenameExtension: $0, conformingTo: .data) }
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

    private func queueFiles(_ change: HomeLibraryChange) {
        pendingLibraryFiles.append(change)
        resumeFiles()
    }

    func resumeFiles() {
        guard !busy, merge == nil, !addingReference, !pendingLibraryFiles.isEmpty else { return }
        changeLibrary(pendingLibraryFiles.removeFirst())
    }

    func chooseMergeFile(extensions: [String], revision: UInt64? = nil) {
        guard let window, !busy, merge?.revision == revision else { return }
        let panel = NSOpenPanel()
        panel.allowedContentTypes = extensions.compactMap { UTType(filenameExtension: $0, conformingTo: .data) }
        panel.beginSheetModal(for: window.attachedSheet ?? window) { [weak self] result in
            guard let self, result == .OK, let file = panel.url, self.merge?.revision == revision else { return }
            if let revision {
                self.changeLibrary(.previewMergeText(path: file.path, revision: revision))
            } else {
                self.changeLibrary(.readMerge(path: file.path))
            }
        }
    }

    func toggleMerge(_ line: HomeMergeLine, revision: UInt64) {
        guard merge?.revision == revision, line.enabled else { return }
        changeLibrary(.toggleMerge(id: line.id, revision: revision))
    }

    func applyMerge(_ review: HomeMergeView) {
        guard merge?.revision == review.revision, review.canApply else { return }
        changeLibrary(.applyMerge(revision: review.revision))
    }

    private var recordReply: ((RecordForm?) -> Void)?

    func recordForm(draft: RecordDraft?) async throws -> RecordForm {
        try await engine.requestHomeRecord(.init(draft: draft, language: PickerWords.language))
    }

    func saveRecord(_ draft: RecordDraft, reply: @escaping (RecordForm?) -> Void) {
        guard !busy else { return }
        recordReply = reply
        changeLibrary(.save(draft: draft))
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

        init() {}

        init(_ query: HomeLibraryQuery) {
            list = query.list
            source = query.source
            year = query.year
            pdf = query.pdf
            self.query = query.query
            sort = query.sort
        }

        func request(selected: ItemRef? = nil, offset: UInt64 = 0) -> HomeLibraryQuery {
            HomeLibraryQuery(list: list, offset: offset, pdf: pdf, query: query, selected: selected, sort: sort,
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
        librarySelection = nil
        libraryPane = nil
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
        librarySelection = selection.count == 1 ? selection.first : nil
        if libraryPane == .check { libraryPane = nil }
        if librarySelection != nil { readLibrary() }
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

    func attachPdf(to row: HomeLibraryRow) {
        guard let window, let words = library?.words, !busy else { return }
        let panel = NSOpenPanel()
        panel.message = words.attachPdf
        panel.allowedContentTypes = [.pdf]
        panel.beginSheetModal(for: window.attachedSheet ?? window) { [weak self] result in
            guard result == .OK, let url = panel.url else { return }
            self?.changeLibrary(.attachPdf(author: row.author, item: row.item, path: url.path, title: row.title, year: row.year))
        }
    }

    func selectAllLibraryItems() { readLibrary(all: true) }

    func moreLibraryItems() {
        guard !libraryLoading, let library, libraryRows.count < library.total else { return }
        readLibrary(more: true)
    }

    /// A reference added meanwhile moves the last row shown onto the next page.
    nonisolated static func appending(_ page: [HomeLibraryRow], to rows: [HomeLibraryRow]) -> [HomeLibraryRow] {
        let known = Set(rows.map(\.item))
        return rows + page.filter { !known.contains($0.item) }
    }

    private func readLibrary(more: Bool = false, all: Bool = false) {
        guard model != nil, !retired else { return }
        libraryTask?.cancel()
        var prior = library.map { LibraryFilters($0.query) }
        prior?.sort = libraryFilters.sort
        let loaded = more || prior == libraryFilters ? libraryRows.count : 0
        let filters = libraryFilters
        let selected = librarySelection
        let query = filters.request(selected: selected, offset: more ? UInt64(loaded) : 0)
        libraryLoading = true
        selectingAll = all
        libraryTask = Task { [weak self, engine] in
            do {
                let result = try await engine.requestHomeBrowse(.init(language: PickerWords.language, query: query, selectAll: all))
                try Task.checkCancellation()
                var rows = more ? Self.appending(result.rows, to: self?.libraryRows ?? []) : result.rows
                while !more && rows.count < loaded && rows.count < result.total {
                    let next = filters.request(selected: selected, offset: UInt64(rows.count))
                    let page = try await engine.requestHomeBrowse(.init(language: PickerWords.language, query: next, selectAll: nil))
                    try Task.checkCancellation()
                    let longer = Self.appending(page.rows, to: rows)
                    guard longer.count > rows.count else { break }
                    rows = longer
                }
                guard let self else { return }
                libraryRows = rows
                library = result
                if all {
                    chosen = Set(result.selection)
                    // One reference's details would hide that every other one is chosen too.
                    librarySelection = nil
                    libraryPane = nil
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
        panel.prompt = model.words.chooseDocument
        panel.allowedContentTypes = model.documentExtensions.compactMap { UTType(filenameExtension: $0, conformingTo: .data) }
        panel.beginSheetModal(for: window) { [weak self] result in
            guard result == .OK, let url = panel.url else { return }
            self?.open(url)
        }
    }

    func finishDocument(_ file: HomeSave) {
        guard let document else { return }
        save(name: file.basename, ext: file.extension) { [style] in
            .finishDocument(destination: $0, path: document.path, style: style?.id)
        }
    }

    func exportDocument(_ choice: HomeExport) {
        guard let document else { return }
        save(name: choice.file.basename, ext: choice.file.extension) { [style] in
            .exportDocument(destination: $0, format: choice.format, path: document.path, style: style?.id)
        }
    }

    func exportReferences(_ items: [ItemRef], choice: HomeExport) {
        save(name: choice.file.basename, ext: choice.file.extension) { [style] in
            .exportReferences(destination: $0, format: choice.format, items: items, style: style?.id)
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
        guard !items.isEmpty else { return }
        copyBibliographyOnReply = copy
        if copy { copyToken = ibis_native_begin(false) }
        run(.reviewBibliography(items: items, style: style))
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

    /// Reads the Library page beside any job, so it never holds up what the person does next.
    /// While Zotero is still being read, the page shows what was last known and asks again.
    func readOverview() {
        guard model != nil, !retired else { return }
        overviewTask?.cancel()
        if overview == nil { messages[.library] = nil }
        let source = libraryFile
        overviewTask = Task { [weak self, engine] in
            do {
                var again = false
                while true {
                    let result = try await engine.requestHomeOverview(.init(
                        again: again, language: PickerWords.language, libraryFile: source?.path))
                    guard !Task.isCancelled, let self, libraryFile == source else { return }
                    if overview?.path != result.path || overview?.name != result.name || result.problem != nil {
                        reports[.library] = nil
                    }
                    overview = result
                    // The rows come from what this just read, so they are asked for after it.
                    if result.rowsChanged, section == .library { readLibrary() }
                    guard let wait = result.readAgainMs else { return }
                    again = true
                    try await Task.sleep(for: .milliseconds(wait))
                }
            } catch {
                guard !Task.isCancelled, let self, libraryFile == source else { return }
                overview = nil
                reports[.library] = nil
                messages[.library] = problem(error)
            }
        }
    }

    /// Only a batch opens a sheet. A no-op leaves no pending confirmation.
    func preview(in destination: HomeSection? = nil, finding: Int? = nil, recheck: String? = nil, _ offer: HomeOffer) {
        guard !busy else { return }
        let destination = destination ?? section
        reviewing = nil
        busy = true
        messages[destination] = nil
        Task {
            defer { end(section: destination) }
            do {
                switch try await engine.requestBibRun(.offered(apply: nil, offer: offer)) {
                case let .preview(apply, changes):
                    guard section == destination else { return }
                    switch changes.presentation {
                    case .unchanged: messages[destination] = changes.summary
                    case .inline, .diff, .batch:
                        reviewing = ChangeReview(changes: changes, section: destination, finding: finding,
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
        case let .merge(extensions):
            chooseMergeFile(extensions: extensions)
        case .checkLibrary:
            run(.checkLibrary)
        }
    }

    func cancelReview(_ review: ChangeReview) {
        guard !busy, reviewing?.id == review.id else { return }
        reviewing = nil
    }

    func applyReview(_ review: ChangeReview) {
        guard !busy, reviewing?.id == review.id, review.section == section else { return }
        busy = true
        Task {
            var recheck: String?
            do {
                switch try await engine.requestBibRun(review.apply) {
                case let .applied(changes, undo):
                    reviewing = nil
                    receipt = undo.map { undo in
                        ChangeReceipt(text: "\(changes.file) · \(changes.summary)",
                                      undo: .bibliography(undo, recheck: review.recheck))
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
            run(.checkDocument(path: recheck), in: .thisDocument)
        } else {
            end(section: destination)
            if section == .library { readOverview() }
        }
    }

    func undoReceipt() {
        guard let receipt, !busy else { return }
        reviewing = nil
        switch receipt.undo {
        case let .library(undo):
            changeLibrary(.undo(change: undo.change))
        case let .manuscript(change):
            run(.undoRename(path: change.path, token: change.token), in: .thisDocument)
        case let .bibliography(change, document):
            let destination = section
            busy = true
            Task {
                var recheck: String?
                do {
                    switch try await engine.requestBibRun(change) {
                    // Refused or unanswered, Undo stays for another try.
                    case let .undone(message):
                        self.receipt = nil
                        messages[destination] = message
                        recheck = document
                        if document == nil, let file = libraryFile { useLibrary(file) }
                    case let .refused(message): messages[destination] = message
                    default: break
                    }
                } catch { messages[destination] = problem(error) }
                endBib(in: destination, recheck: recheck)
            }
        }
    }

    func dismissReceipt() { receipt = nil }

    func saveBibliography(rich: Bool) {
        guard let bibliography, let filename = model?.words.referencesFilename else { return }
        let content = rich ? bibliography.rtf : bibliography.text
        guard let content else { return }
        chooseSaveDestination(name: filename, ext: rich ? "rtf" : "txt") { [weak self] url in
            do {
                try Data(content.utf8).write(to: url, options: .atomic)
                NoticeHUD.shared.show(PickerWords.text(.bibliographySaved))
            } catch { self?.messages[.thisDocument] = pickerError(error) }
        }
    }

    func openReference(_ item: ItemRef) { run(.openReference(item: item)) }

    func openAddReference(_ input: String = "") {
        guard !addingReference else { return }
        select(.library)
        referenceInput = input
        intake = nil
        addingReference = true
    }

    func pasteIntake() -> Bool {
        guard section == .library, !busy else { return false }
        let board = NSPasteboard.general
        if let files = board.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL],
           !files.isEmpty {
            importLibraryFiles(files)
        } else if let text = board.string(forType: .string), !text.isEmpty {
            changeLibrary(.readIntake(paths: [], text: text))
        } else { return false }
        return true
    }

    var needsPackPreview: Bool {
        sharing && !busy && packSource != nil && reviewedPack == nil && packMessage == nil
    }

    var handoffPack: HomeHandoff? { busy ? nil : reviewedPack?.handoff }

    func acknowledgePack(_ revision: UInt64) {
        run(.acknowledgePack(revision: revision))
    }

    func preparePack() {
        guard let packSource else { return }
        let options = HomePackOptions(folder: packFolder, numbered: numbered, pdfs: includeAttachments,
                                      referenceFiles: includeReferenceFiles, style: packStyle?.id)
        run(.share(options: options, source: packSource))
    }

    func savePack() {
        guard let pack = handoffPack else { return }
        let filename = pack.filename as NSString
        let name = packFolder ? pack.filename : filename.deletingPathExtension
        let ext = packFolder ? nil : filename.pathExtension
        chooseSaveDestination(name: name, ext: ext) { [weak self] destination in
            self?.savePack(pack, to: destination)
        }
    }

    nonisolated static func copyPack(_ source: URL, to destination: URL) throws {
        let files = FileManager.default
        guard try source.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile == true else {
            // A folder never replaces an existing item.
            return try files.copyItem(at: source, to: destination)
        }
        let staged = destination.deletingLastPathComponent().appendingPathComponent("." + UUID().uuidString)
        try files.copyItem(at: source, to: staged)
        guard rename(staged.path, destination.path) == 0 else {
            let code = errno
            try? files.removeItem(at: staged)
            throw NSError(domain: NSPOSIXErrorDomain, code: Int(code))
        }
    }

    private func savePack(_ pack: HomeHandoff, to destination: URL) {
        do {
            try Self.copyPack(URL(fileURLWithPath: pack.path), to: destination)
            reveal(destination.path)
        } catch { packMessage = error.localizedDescription }
    }

    func shareLink(in cloud: HomeCloudFolder, onSaved: ((URL) -> Void)? = nil) {
        guard let pack = handoffPack else { return }
        let root = URL(fileURLWithPath: cloud.path, isDirectory: true)
        let folder = root.appendingPathComponent("Ibis Packs", isDirectory: true)
        do {
            let files = FileManager.default
            var isDirectory: ObjCBool = false
            guard files.fileExists(atPath: root.path, isDirectory: &isDirectory), isDirectory.boolValue else {
                throw CocoaError(.fileNoSuchFile)
            }
            try files.createDirectory(at: folder, withIntermediateDirectories: true)
            try shareLink(pack, from: folder, onSaved: onSaved)
        } catch { packMessage = PickerWords.text(.requestFailed) }
    }

    private func shareLink(_ pack: HomeHandoff, from folder: URL, onSaved: ((URL) -> Void)?) throws {
        let filename = pack.filename as NSString
        let ext = packFolder ? "" : "." + filename.pathExtension
        let name = packFolder ? pack.filename : filename.deletingPathExtension
        let taken = Set(try FileManager.default.contentsOfDirectory(atPath: folder.path).map { $0.lowercased() })
        var candidate = pack.filename
        var suffix = 2
        while taken.contains(candidate.lowercased()) {
            candidate = "\(name) \(suffix)\(ext)"
            suffix += 1
        }
        let destination = folder.appendingPathComponent(candidate)
        try FileManager.default.copyItem(at: URL(fileURLWithPath: pack.path), to: destination)
        if let onSaved { onSaved(destination) }
        else if let window, let view = (window.attachedSheet ?? window).contentView {
            fileSharing.show(destination, relativeTo: view.bounds, of: view)
        }
    }

    func uploadConfirmation(for offer: HomeUploadOffer) -> String? {
        guard let confirmation = offer.confirmation, let pack = handoffPack,
              pack.uploads.contains(offer), !submittedUpload else { return nil }
        return confirmation
    }

    func upload(_ offer: HomeUploadOffer) {
        guard let confirmation = uploadConfirmation(for: offer) else { return }
        submittedUpload = true
        uploadReport = nil
        uploadMessage = nil
        run(.upload(confirmation: confirmation))
    }

    func copyPack() {
        guard let pack = handoffPack else { return }
        if let text = pack.text {
            let item = NSPasteboardItem()
            guard item.setString(text, forType: .string),
                  pack.html.map({ item.setString($0, forType: .html) }) ?? true else { return }
            let pasteboard = NSPasteboard.general
            pasteboard.clearContents()
            packMessage = pasteboard.writeObjects([item]) ? model?.words.listCopied : PickerWords.text(.requestFailed)
        } else {
            guard FileManager.default.fileExists(atPath: pack.path) else {
                packMessage = PickerWords.text(.requestFailed)
                return
            }
            packMessage = FileSharingPicker.copy(URL(fileURLWithPath: pack.path))
                ? model?.words.fileCopied : PickerWords.text(.requestFailed)
        }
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

    private func run(_ work: HomeWork, in section: HomeSection? = nil, checkOnlineAfterChoosing: Bool = false) {
        guard !busy else { return }
        let destination = section ?? self.section
        reviewing = nil
        busy = true
        job = nil
        if work.isPackWork { packMessage = nil }
        else { messages[destination] = nil }
        switch work {
        case .checkDocument, .checkDocumentLocal, .undoRename: clearDocumentReport()
        case .finishDocument, .exportDocument, .exportReferences: savedFiles[destination] = nil
        default: break
        }
        let source = libraryFile
        task = Task { [weak self, startHome] in
            do {
                let request = HomeStartRequest(language: PickerWords.language, libraryFile: source?.path, work: work)
                for try await answer in try await startHome(request) {
                    try Task.checkCancellation()
                    if let opened = answer.openedDocument, self?.job?.openedDocument == nil {
                        if destination == .thisDocument { self?.section = .thisDocument }
                        self?.setDocument(opened)
                    }
                    if !answer.running {
                        self?.complete(answer, work: work, section: destination,
                                       checkOnlineAfterChoosing: checkOnlineAfterChoosing)
                        return
                    }
                    self?.job = answer
                }
                throw LinkError.changed
            } catch {
                guard !Task.isCancelled, let self else { return }
                if case .upload = work { uploadMessage = model?.words.uploadUnknown }
                else if work.isPackWork { packMessage = problem(error) }
                else { messages[destination] = problem(error) }
                if destination == .thisDocument, document == nil { messages[self.section] = messages[destination] }
                end(section: destination)
            }
        }
    }

    private func complete(_ answer: HomeJobState, work: HomeWork, section destination: HomeSection,
                          checkOnlineAfterChoosing: Bool) {
        guard !retired else { return close() }
        guard let result = answer.result else {
            if case .upload = work { uploadMessage = answer.status.isEmpty ? model?.words.uploadUnknown : answer.status }
            else if work.isPackWork { packMessage = answer.status }
            else { messages[destination] = answer.status }
            if destination == .thisDocument, document == nil { messages[section] = answer.status }
            end(section: destination)
            // Refused when the reference changed: show it as it is now.
            if case .libraryChange = work { readLibrary() }
            return
        }
        switch result {
        case let .document(next):
            if destination == .thisDocument { section = .thisDocument }
            setDocument(next)
        case let .report(report):
            switch work {
            case .finishDocument, .exportDocument, .exportReferences:
                savedFiles[destination] = report
                end(section: destination)
                return
            default: break
            }
            if case .undoRename = work { receipt = nil }
            if let undo = report.undo {
                receipt = ChangeReceipt(text: undo.text, undo: .manuscript(undo))
            }
            if case .upload = work {
                if sharing { uploadReport = report }
            } else {
                reports[destination] = report
                if let tools = report.tools {
                    evidence = nil
                    if case .openDocument = work { remember(URL(fileURLWithPath: tools.path)) }
                    pendingBibliography = (destination, tools.items)
                }
            }
        case let .pack(pack):
            if sharing { reviewedPack = pack }
        case let .copied(html, message, rtf, text):
            messages[destination] = write(text, html: html, rtf: rtf, token: copyToken)
                ? message : PickerWords.text(.requestFailed)
        case let .bibliography(html, rtf, text):
            if copyBibliographyOnReply {
                if write(text, html: html, rtf: rtf, token: copyToken) {
                    NoticeHUD.shared.show(PickerWords.text(.bibliographyCopied), kind: .copy)
                } else { messages[destination] = PickerWords.text(.requestFailed) }
            } else {
                bibliographies[destination] = Bibliography(text: text, html: html, rtf: rtf)
            }
        case let .open(uri):
            if let url = URL(string: uri), NSWorkspace.shared.open(url) {}
            else { messages[destination] = PickerWords.text(.requestFailed) }
        case let .merge(review):
            merge = review
        case let .intake(review):
            intake = review
            addingReference = true
        case let .read(item): openPreview?(item)
        case let .recordProblems(form):
            recordReply?(form)
        case let .libraryChanged(item, message, undo):
            if case .library? = receipt?.undo { receipt = nil }
            if case .libraryChange(change: .applyMerge) = work {
                merge = nil
                receipt = undo.map { ChangeReceipt(text: message, undo: .library($0)) }
            }
            addingReference = false
            intake = nil
            recordReply?(nil)
            chosen = []
            librarySelection = item
            if case .library? = receipt?.undo { messages[destination] = nil }
            else { messages[destination] = message }
            readOverview()
        }
        if case .checkLibrary = work, case let .report(report) = result {
            readOverview()
            messages[destination] = nil
            libraryPane = .check
            end(section: destination, reviewing: report)
            return
        }
        end(section: destination)
        if checkOnlineAfterChoosing, case let .document(next) = result {
            run(.checkDocument(path: next.path), in: destination)
        } else if let pending = pendingBibliography.take(), !busy, !pending.items.isEmpty {
            copyBibliographyOnReply = false
            run(.reviewBibliography(items: pending.items, style: styles[pending.section]?.id), in: pending.section)
        } else if overview == nil {
            // A check, a tidy or a new library changes what the Library page says.
            readOverview()
        }
    }

    private func write(_ text: String, html: String?, rtf: String?, token: UInt32) -> Bool {
        withUtf8(text) { text in withUtf8(html) { html in withUtf8(rtf) { rtf in
            ibis_native_write(token, text, html, rtf, false, false) != 0
        } } }
    }

    private func end(section destination: HomeSection, reviewing report: HomeReport? = nil) {
        recordReply = nil
        guard !retired else { return close() }
        busy = false
        job = nil
        task = nil
        if let fixes = report?.fixes {
            preview(in: destination, fixes)
        } else if let pendingShare {
            self.pendingShare = nil
            share(pendingShare.references, asDraft: pendingShare.draft)
        } else if let pendingDocument {
            self.pendingDocument = nil
            open(pendingDocument.url, checkOnline: pendingDocument.checkOnline)
        } else if !pendingLibraryFiles.isEmpty {
            resumeFiles()
        } else if section != destination {
            refresh()
        }
    }

    private func save(name: String, ext: String?, in section: HomeSection? = nil, work: @escaping (String) -> HomeWork) {
        chooseSaveDestination(name: name, ext: ext) { [weak self] url in self?.run(work(url.path), in: section) }
    }

    private func chooseSaveDestination(name: String, ext: String?, save: @escaping (URL) -> Void) {
        guard let window, !busy else { return }
        let panel = NSSavePanel()
        panel.offer(ext.map { name + "." + $0 } ?? name, ext: ext)
        panel.beginSheetModal(for: window.attachedSheet ?? window) { result in
            if result == .OK, let url = panel.url { save(url) }
        }
    }

    private func clearShareReport() {
        reviewedPack = nil
        packMessage = nil
        uploadReport = nil
        uploadMessage = nil
        submittedUpload = false
    }

    // MARK: Recent documents

    private func setDocument(_ document: HomeDocument) {
        if let path = receipt?.document, path != document.path { receipt = nil }
        if self.document?.path != document.path { styles[.thisDocument] = nil }
        self.document = document
        clearDocumentReport()
    }

    private func clearDocumentReport() {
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

private extension HomeWork {
    var isPackWork: Bool {
        switch self {
        case .share, .acknowledgePack, .upload: true
        default: false
        }
    }
}
