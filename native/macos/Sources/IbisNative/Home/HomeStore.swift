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
    @Published private(set) var librarySavedSearch: String?
    @Published private(set) var librarySelection: ItemRef?
    @Published private(set) var libraryLoading = false
    @Published var showingLibraryDetail = false
    private var libraryTask: Task<Void, Never>?
    private var pendingLibraryFiles: [String] = []

    /// The configured library's file tools, also available from Cited.
    @Published private(set) var overview: HomeLibraryOverview?
    private var overviewTask: Task<Void, Never>?
    @Published private(set) var groups: [HomeCitedGroup] = []
    @Published private(set) var citedSinceOpening = false
    @Published private(set) var reports: [HomeSection: HomeReport] = [:]
    @Published private(set) var messages: [HomeSection: String] = [:]
    @Published private(set) var job: HomeJobState?
    @Published private(set) var busy = false
    @Published var addingReference = false
    @Published var referenceInput = ""
    @Published private(set) var referenceTarget: String?
    @Published private(set) var bibliographies: [HomeSection: Bibliography] = [:]
    @Published var style: SettingsCatalogueOption? {
        didSet { if style?.id != oldValue?.id { renderShownBibliography() } }
    }
    @Published var sharing = false {
        didSet {
            if !sharing {
                includeZenodoAttachments = false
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
    weak var aiAdditions: AiAdditions?
    @Published private(set) var chosen: [HomeReference] = []
    @Published var shareSource: ShareSource = .references {
        didSet { if shareSource != oldValue { clearShareReport() } }
    }
    /// A pack carries the reading list and the attached files unless the person changes
    /// it; the files a reference manager imports are an extra. Both choices stay.
    @Published var includeAttachments: Bool {
        didSet {
            guard includeAttachments != oldValue else { return }
            defaults.set(includeAttachments, forKey: Self.pdfsKey)
            clearShareReport()
        }
    }
    @Published var numbered = false {
        didSet { if numbered != oldValue { clearShareReport() } }
    }
    @Published var includeZenodoAttachments = false
    @Published var includeReferenceFiles: Bool {
        didSet {
            guard includeReferenceFiles != oldValue else { return }
            defaults.set(includeReferenceFiles, forKey: Self.referenceFilesKey)
            clearShareReport()
        }
    }
    /// Only a reading list: Copy gives formatted text rather than a file.
    var packIsText: Bool { !includeAttachments && !includeReferenceFiles }
    private static let pdfsKey = "SharePackPDFs"
    private static let referenceFilesKey = "SharePackReferenceFiles"
    /// The pack Copy is writing, and whether it goes on the clipboard as text.
    private typealias PendingCopy = (url: URL, text: Bool, changeCount: Int)
    private var pendingCopy: PendingCopy?
    private var stagedPack: URL?
    @Published var packStyle: SettingsCatalogueOption? {
        didSet { if packStyle?.id != oldValue?.id { clearShareReport() } }
    }
    @Published var packFolder = false {
        didSet { if packFolder != oldValue { clearShareReport() } }
    }

    enum ShareSource: Hashable {
        case references, document
    }

    /// A preview belongs to the tool section or the exact finding that requested it.
    struct ChangeReview: Identifiable {
        let id = UUID()
        let changes: ChangeSet
        let section: HomeSection
        let finding: Int?
        /// The same request with the confirmation that makes exactly this change.
        let request: BibRequest
        /// The document to check again once the change is made or undone.
        let recheck: String?
    }

    /// What the last applied change did, with its Undo.
    struct ChangeReceipt {
        let text: String
        enum Undo {
            case manuscript(HomeUndo)
            case bibliography(path: String, token: Fingerprint, recheck: String?)
        }
        let undo: Undo

        var document: String? {
            switch undo {
            case let .manuscript(change): change.path
            case let .bibliography(_, _, recheck): recheck
            }
        }
    }

    weak var window: NSWindow?
    var openPreview: ((ItemRef) -> Void)?
    let openPicker: () -> Void
    let openZenodoSettings: () -> Void
    var didAppendProject: ((ProjectAppendUndo) -> Void)?
    private let engine: EngineClient
    private let defaults: PreferenceStore
    private let startHome: (HomeStartRequest) async throws -> EngineClient.HomeJobs
    private let noteRecentDocument: (URL) -> Void
    private let zenodoTokens: any ZenodoTokenStore
    private let fileSharing = FileSharingPicker()
    private let useLibrary: (URL) -> Void
    private let dropPDF: (URL) -> Void
    private let lookup: (String) -> Void
    private var submittedReference: String?
    private var libraryFile: URL?
    @Published private(set) var referenceRevision: UInt64 = 0
    private var referenceSearch: LibraryEngine?
    private var draft: [ItemRef] = []
    private var task: Task<Void, Never>?
    private var pendingDocument: (url: URL, checkOnline: Bool)?
    private var pendingCitedScope: Bool?
    private var copyToken: UInt32 = 0
    private var copyBibliographyOnReply = false
    private var pendingBibliography: (section: HomeSection, items: [ItemRef])?
    private var loading = false

    struct Bibliography {
        let text: String
        let html: String?
        let rtf: String?
    }

    var citedReferences: [HomeReference] {
        var seen = Set<ItemRef>()
        return groups.flatMap(\.references).filter { seen.insert($0.item).inserted }
    }

    /// The shown section's bibliography: the document's, or the cited references'.
    var bibliography: Bibliography? { bibliographies[section] }

    /// The references the shown section lists, for its bibliography.
    var shownItems: [ItemRef] { items(in: section) }

    private func items(in section: HomeSection) -> [ItemRef] {
        switch section {
        case .thisDocument:
            var seen = Set<ItemRef>()
            return (reports[.thisDocument]?.citations ?? []).flatMap(\.items).filter { seen.insert($0).inserted }
        case .cited: return citedReferences.map(\.item)
        case .library, .addedByAi, .share: return []
        }
    }

    /// The open document first, then the system's recent ones the window can read.
    var sidebarDocuments: [URL] {
        let open = document.map { URL(fileURLWithPath: $0.path) }
        let readable = Set(model?.documentExtensions ?? [])
        let recent = recentDocuments.filter {
            readable.contains($0.pathExtension.lowercased()) && $0.standardizedFileURL != open?.standardizedFileURL
        }
        return (open.map { [$0] } ?? []) + recent
    }

    init(engine: EngineClient, libraryFile: URL?, openPicker: @escaping () -> Void,
         useLibrary: @escaping (URL) -> Void,
         dropPDF: @escaping (URL) -> Void, lookup: @escaping (String) -> Void,
         openZenodoSettings: @escaping () -> Void = {},
         defaults: PreferenceStore = UserDefaults.standard,
         zenodoTokens: any ZenodoTokenStore = ZenodoKeychain(),
         startHome: ((HomeStartRequest) async throws -> EngineClient.HomeJobs)? = nil,
         noteRecentDocument: ((URL) -> Void)? = nil) {
        self.engine = engine
        self.defaults = defaults
        includeAttachments = defaults.object(forKey: Self.pdfsKey) as? Bool ?? true
        includeReferenceFiles = defaults.object(forKey: Self.referenceFilesKey) as? Bool ?? false
        self.startHome = startHome ?? engine.startHome
        self.noteRecentDocument = noteRecentDocument ?? { NSDocumentController.shared.noteNewRecentDocumentURL($0) }
        self.zenodoTokens = zenodoTokens
        self.libraryFile = libraryFile
        self.openPicker = openPicker
        self.openZenodoSettings = openZenodoSettings
        self.useLibrary = useLibrary
        self.dropPDF = dropPDF
        self.lookup = lookup
        recentDocuments = Self.recents()
    }

    func load() async {
        guard model == nil, !loading else { return }
        loading = true
        defer { loading = false }
        do {
            model = try await engine.homeModel(PickerWords.language)
            messages[section] = nil
            if !busy { refresh() }
        } catch {
            if !Task.isCancelled { messages[section] = problem(error) }
        }
    }

    func select(_ section: HomeSection) {
        // Share is a sheet over the shown section, not a page of its own.
        if section == .share { sharing = true; return }
        guard self.section != section, section != .thisDocument || document != nil else { return }
        if !busy { reviewing = nil }
        self.section = section
        if !busy { refresh() }
    }

    func showCited(sinceOpening: Bool) {
        if busy {
            pendingCitedScope = sinceOpening
            return
        }
        let changed = section != .cited || citedSinceOpening != sinceOpening
        citedSinceOpening = sinceOpening
        section = .cited
        if changed {
            groups = []
            refresh()
        }
    }

    func select(index: Int) -> Bool {
        guard let sections = model?.sections, sections.indices.contains(index) else { return false }
        let requested = sections[index].section
        guard requested != .thisDocument || document != nil else { return false }
        select(requested)
        return true
    }

    func setDraft(_ items: [ItemRef]) {
        if draft != items {
            draft = items
            if shareSource == .references && chosen.isEmpty { clearShareReport() }
        }
    }

    func share(_ references: [HomeReference]) {
        chosen = references
        shareSource = .references
        clearShareReport()
        sharing = true
    }

    func cancel() {
        if let job, job.cancellable { engine.cancelHome(job.id) }
    }

    func close() {
        task?.cancel()
        libraryTask?.cancel()
        overviewTask?.cancel()
        pendingLibraryFiles.removeAll()
        Task { [engine] in await engine.closeHome() }
    }

    func refresh() {
        switch section {
        case .cited:
            readOverview()
            run(citedSinceOpening ? .citedSinceOpening : .cited)
        case .library:
            readLibrary()
            readOverview()
        case .thisDocument: break
        case .addedByAi, .share: break
        }
    }

    func hideHistory() {
        guard !groups.isEmpty else { return }
        groups = []
        if section == .cited && !busy { refresh() }
    }

    func updateCited() {
        if section == .cited && !busy { refresh() }
    }

    @discardableResult
    func open(_ url: URL) -> Bool {
        open(url, checkOnline: false)
    }

    @discardableResult
    private func open(_ url: URL, checkOnline: Bool) -> Bool {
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
        let files = urls.filter(\.isFileURL)
        guard let file = files.first else { return }
        let documentExtensions = Set(model?.documentExtensions ?? [])
        if let manuscript = files.first(where: { documentExtensions.contains($0.pathExtension.lowercased()) }) {
            open(manuscript)
        } else if section == .library {
            importLibraryFiles(files)
        } else if file.pathExtension.lowercased() == "pdf", files.count == 1 {
            dropPDF(file)
        }
    }

    func chooseLibraryFiles() {
        guard let window, let words = library?.words, !busy else { return }
        let panel = NSOpenPanel()
        panel.prompt = words.importFiles
        panel.canChooseDirectories = false
        panel.allowedContentTypes = (model?.libraryImportExtensions ?? [])
            .compactMap { UTType(filenameExtension: $0, conformingTo: .data) }
        panel.allowsMultipleSelection = true
        panel.beginSheetModal(for: window) { [weak self] result in
            if result == .OK { self?.importLibraryFiles(panel.urls) }
        }
    }

    private func importLibraryFiles(_ urls: [URL]) {
        let paths = urls.filter(\.isFileURL).map(\.path)
        guard !paths.isEmpty else { return }
        if busy { pendingLibraryFiles.append(contentsOf: paths) }
        else { changeLibrary(.importFiles(paths: paths)) }
    }

    func changeLibrary(_ change: HomeLibraryChange) {
        run(.libraryChange(change: change), in: .library)
    }

    struct LibraryFilters {
        var collection: String?
        var pdf: HomeLibraryPdf?
        var query = ""
        var sort: HomeLibrarySort?
        var trash = false

        init() {}

        init(_ query: HomeLibraryQuery) {
            collection = query.collection
            pdf = query.pdf
            self.query = query.query
            sort = query.sort
            trash = query.trash
        }

        func request(savedSearch: String? = nil, selected: ItemRef? = nil) -> HomeLibraryQuery {
            HomeLibraryQuery(collection: collection, pdf: pdf, query: query,
                             savedSearch: savedSearch, selected: selected, sort: sort, trash: trash)
        }
    }

    var displayedLibraryFilters: LibraryFilters {
        if let librarySavedSearch, let query = library?.query, query.savedSearch == librarySavedSearch {
            return LibraryFilters(query)
        }
        return libraryFilters
    }

    func setLibraryFilter<Value>(_ key: WritableKeyPath<LibraryFilters, Value>, to value: Value) {
        var filters = displayedLibraryFilters
        filters[keyPath: key] = value
        libraryFilters = filters
        librarySavedSearch = nil
        readLibrary()
    }

    func selectLibrarySearch(_ id: String?) {
        guard librarySavedSearch != id else { return }
        librarySavedSearch = id
        readLibrary()
    }

    func selectLibraryItem(_ item: ItemRef) {
        showingLibraryDetail = true
        guard librarySelection != item else { return }
        librarySelection = item
        readLibrary()
    }

    private func readLibrary() {
        guard model != nil else { return }
        libraryTask?.cancel()
        let query = libraryFilters.request(savedSearch: librarySavedSearch, selected: librarySelection)
        libraryLoading = true
        libraryTask = Task { [weak self, engine] in
            do {
                let library = try await engine.homeBrowse(PickerWords.language, query: query)
                guard !Task.isCancelled else { return }
                self?.library = library
                self?.libraryReadError = nil
                self?.libraryLoading = false
            } catch {
                guard !Task.isCancelled, let self else { return }
                libraryReadError = problem(error)
                libraryLoading = false
            }
        }
    }

    func chooseDocument() {
        guard let window, let model, !busy else { return }
        let panel = NSOpenPanel()
        panel.prompt = model.words.chooseDocument
        panel.allowedContentTypes = model.documentExtensions.compactMap { UTType(filenameExtension: $0, conformingTo: .data) }
        let sharing = self.sharing && shareSource == .document
        panel.beginSheetModal(for: window) { [weak self] result in
            guard result == .OK, let url = panel.url else { return }
            self?.didChooseDocument(url, forSharing: sharing)
        }
    }

    func didChooseDocument(_ url: URL, forSharing: Bool) {
        if forSharing { run(.chooseDocument(path: url.path)) }
        else { open(url) }
    }

    func openAndCheck(_ file: URL) {
        open(file, checkOnline: true)
    }

    func finishDocument(style: String?) {
        guard let document, let ext = document.finishExtension, let words = model?.words else { return }
        save(name: stem(document.name) + "-" + words.finishedSuffix, ext: ext) {
            .finishDocument(destination: $0, path: document.path, style: style)
        }
    }

    func exportDocument(_ format: HomeExportFormat) {
        guard let document else { return }
        let name = stem(document.name)
        let filename = format == .readingListMarkdown && document.name.lowercased().hasSuffix(".md")
            ? name + "-" + (model?.words.referencesFilename ?? "references") : name
        save(name: format == .citationCff ? "CITATION" : filename, ext: ext(format)) {
            .exportDocument(destination: $0, format: format, path: document.path)
        }
    }

    func exportReferences(_ items: [ItemRef], format: HomeExportFormat) {
        guard let filename = model?.words.referencesFilename else { return }
        save(name: format == .citationCff ? "CITATION" : filename, ext: ext(format)) { .exportReferences(destination: $0, format: format, items: items) }
    }

    func startReferences() {
        guard let filename = model?.words.referencesFilename else { return }
        save(name: filename, ext: "bib") { .startReferences(destination: $0) }
    }

    func copy(_ items: [ItemRef], app: String?) {
        guard !busy else { return }
        copyToken = ibis_native_begin()
        run(.copyCitation(app: app, items: items))
    }

    func renderBibliography(_ items: [ItemRef], style: String? = nil, copy: Bool = false) {
        guard !busy else { return }
        if !copy { bibliographies[section] = nil }
        guard !items.isEmpty else { return }
        copyBibliographyOnReply = copy
        if copy { copyToken = ibis_native_begin() }
        run(.reviewBibliography(items: items, style: style))
    }

    func copyBibliography() {
        guard let bibliography else {
            renderBibliography(shownItems, style: style?.id, copy: true)
            return
        }
        let token = ibis_native_begin()
        let copied = write(bibliography.text, html: bibliography.html, rtf: bibliography.rtf, token: token)
        if copied {
            NoticeHUD.shared.show(PickerWords.text(.bibliographyCopied), kind: .copy)
        } else { messages[section] = PickerWords.text(.requestFailed) }
    }

    private func renderShownBibliography() {
        bibliographies[section] = nil
        if !shownItems.isEmpty { renderBibliography(shownItems, style: style?.id) }
    }

    // MARK: Review Changes

    /// Reads the Library page beside any job, so it never holds up what the person does next.
    private func readOverview() {
        guard model != nil else { return }
        overviewTask?.cancel()
        let source = libraryFile
        overviewTask = Task { [weak self, engine] in
            guard let overview = try? await engine.homeOverview(PickerWords.language, libraryFile: source),
                  !Task.isCancelled else { return }
            guard self?.libraryFile == source else { return }
            self?.overview = overview
        }
    }

    /// Only a batch opens a sheet. A no-op leaves no pending confirmation.
    func preview(in destination: HomeSection? = nil, finding: Int? = nil, recheck: String? = nil,
                 _ request: @escaping (Fingerprint?) -> BibRequest) {
        guard !busy else { return }
        let destination = destination ?? section
        reviewing = nil
        busy = true
        messages[destination] = nil
        Task {
            defer { end(section: destination) }
            do {
                switch try await engine.bib(request(nil)) {
                case let .preview(changes, _, _, _, _, _, _, _, _, _):
                    guard section == destination else { return }
                    switch changes.presentation {
                    case .unchanged: messages[destination] = changes.summary
                    case .inline, .diff, .batch:
                        reviewing = ChangeReview(changes: changes, section: destination, finding: finding,
                                                 request: request(changes.confirm), recheck: recheck)
                    }
                case .refused:
                    messages[destination] = PickerWords.text(.requestFailed)
                default: break
                }
            } catch { messages[destination] = problem(error) }
        }
    }

    func perform(_ action: HomeAction, finding: Int? = nil) {
        guard !busy else { return }
        if let finding {
            guard let findings = reports[section]?.findings, findings.indices.contains(finding),
                  findings[finding].action == action else { return }
        }
        switch action.target {
        case let .add(entries, file, path):
            let citations = entries.map { CitedAs(item: .id(value: $0.item), key: $0.key) }
            preview(finding: finding, recheck: path) {
                .add(apply: $0, entries: citations, path: file, revision: action.revision)
            }
        case let .rename(_, _, from, line, path, to):
            run(.renameKey(from: from, line: line, path: path, revision: action.revision, to: to))
        case let .zoteroCollection(confirm, library, _, path):
            run(.zoteroCollection(confirm: confirm, library: library, path: path, revision: action.revision))
        case let .archive(url):
            run(.archiveLink(revision: action.revision, url: url))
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
        case .checkLibrary:
            run(.checkLibrary)
        case let .tidyFile(path):
            preview { .fix(apply: $0, capitals: true, documents: nil, files: nil, journals: true, keys: nil, path: path, pdfs: nil, set: nil, sort: nil) }
        case let .renameFiles(path):
            preview { .fix(apply: $0, capitals: nil, documents: nil, files: true, journals: nil, keys: nil, path: path, pdfs: nil, set: nil, sort: nil) }
        case let .freePdfs(path):
            preview { .fix(apply: $0, capitals: nil, documents: nil, files: nil, journals: nil, keys: nil, path: path, pdfs: true, set: nil, sort: nil) }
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
                switch try await engine.bib(review.request) {
                case let .applied(changes, _, _, _, _, _, _, _, _, undo):
                    reviewing = nil
                    receipt = undo.map { token in
                        ChangeReceipt(text: "\(changes.file) · \(changes.summary)",
                                      undo: .bibliography(path: review.request.path, token: token, recheck: review.recheck))
                    }
                    recheck = review.recheck
                    if recheck == nil, let file = libraryFile { useLibrary(file) }
                case .refused:
                    reviewing = nil
                    messages[review.section] = PickerWords.text(.requestFailed)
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
        if let recheck, document?.path == recheck, pendingDocument == nil {
            reports[.thisDocument] = nil
            busy = false
            run(.checkDocument(path: recheck), in: .thisDocument)
        } else {
            end(section: destination)
        }
    }

    func undoReceipt() {
        guard let receipt, !busy else { return }
        reviewing = nil
        switch receipt.undo {
        case let .manuscript(change):
            self.receipt = nil
            run(.undoRename(path: change.path, token: change.token), in: .thisDocument)
        case let .bibliography(path, token, document):
            let destination = section
            busy = true
            Task {
                var recheck: String?
                do {
                    if case .undone = try await engine.bib(.undo(path: path, token: token)) {
                        recheck = document
                        if document == nil, let file = libraryFile { useLibrary(file) }
                    } else {
                        messages[destination] = PickerWords.text(.requestFailed)
                    }
                    self.receipt = nil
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
            } catch { self?.messages[.cited] = pickerError(error) }
        }
    }

    func searchReferences(_ query: String) async throws -> [LibraryReferenceMatch] {
        if referenceSearch == nil {
            referenceSearch = engine.libraryReader(file: libraryFile) { [weak self] in
                Task { @MainActor in self?.referenceRevision &+= 1 }
            }
        }
        guard let referenceSearch else { return [] }
        return try await referenceSearch.search(query, language: PickerWords.language)
    }

    func openReference(_ item: ItemRef) { run(.openReference(item: item)) }

    func openAddReference(_ input: String = "") {
        guard !addingReference else { return }
        referenceInput = input
        referenceTarget = nil
        addingReference = true
        Task {
            let saved = libraryFile == nil ? try? await engine.readSettings() : nil
            let selected = libraryFile ?? saved?.libraries.first?.file.map(URL.init(fileURLWithPath:))
            if addingReference, let selected, selected.pathExtension.lowercased() == "bib" {
                referenceTarget = selected.lastPathComponent
            }
        }
    }

    func submitReference() {
        let text = referenceInput.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        submittedReference = text
        addingReference = false
    }

    func lookUpSubmittedReference() {
        if let text = submittedReference.take() { lookup(text) }
    }

    @Published private(set) var packSummary: String?

    var needsPackPreview: Bool {
        sharing && !busy && packSource != nil && packSummary == nil && messages[.share] == nil
    }

    var packSource: HomePackSource? {
        switch shareSource {
        case .references:
            if !chosen.isEmpty { .selection(items: chosen.map(\.item)) }
            else { draft.isEmpty ? .draft : .selection(items: draft) }
        case .document: document.map { .document(path: $0.path) }
        }
    }

    func pack(save writing: Bool) {
        guard let source = packSource else { return }
        let folder = packFolder
        if writing {
            guard let filename = model?.words.referencesFilename else { return }
            chooseSaveDestination(name: filename, ext: folder ? nil : "zip") { [weak self] url in
                self?.savePack(to: url)
            }
        } else {
            run(packWork(source, destination: nil, folder: folder), in: .share)
        }
    }

    func savePack(to destination: URL) {
        guard let source = packSource else { return }
        run(packWork(source, destination: destination, folder: packFolder), in: .share)
    }

    private func packWork(_ source: HomePackSource, destination: URL?, folder: Bool) -> HomeWork {
        .share(destination: destination?.path, folder: folder, numbered: numbered, pdfs: includeAttachments,
               referenceFiles: includeReferenceFiles, source: source, style: packStyle?.id)
    }

    func shareLink(in cloud: HomeCloudFolder, onSaved: ((URL) -> Void)? = nil) {
        guard let source = packSource, let name = model?.words.referencesFilename, !busy else { return }
        let root = URL(fileURLWithPath: cloud.path, isDirectory: true)
        let folder = root.appendingPathComponent("Ibis Packs", isDirectory: true)
        do {
            // The provider's root must still exist when the person chooses it.
            var isDirectory: ObjCBool = false
            let files = FileManager.default
            guard files.fileExists(atPath: root.path, isDirectory: &isDirectory), isDirectory.boolValue else {
                throw CocoaError(.fileNoSuchFile)
            }
            try files.createDirectory(at: folder, withIntermediateDirectories: true)
            let taken = Set(try files.contentsOfDirectory(atPath: folder.path).map { $0.lowercased() })
            var candidate = name + ".zip"
            var suffix = 2
            while taken.contains(candidate.lowercased()) {
                candidate = "\(name) \(suffix).zip"
                suffix += 1
            }
            let destination = folder.appendingPathComponent(candidate)
            run(packWork(source, destination: destination, folder: false), in: .share) { [weak self] report in
                guard report.saved == destination.path else { return }
                if let onSaved { onSaved(destination) }
                else if let self, self.sharing, let window = self.window,
                        let view = (window.attachedSheet ?? window).contentView {
                    self.fileSharing.show(destination, relativeTo: view.bounds, of: view)
                }
            }
        } catch { messages[.share] = PickerWords.text(.requestFailed) }
    }

    func uploadToZenodo() {
        guard let source = packSource, !busy else { return }
        do {
            guard let token = try zenodoTokens.readToken() else {
                openZenodoSettings()
                return
            }
            // Upload has its own attachment switch. Keep the local pack preview intact.
            reports[.share] = nil
            run(.upload(numbered: numbered, pdfs: includeZenodoAttachments, referenceFiles: includeReferenceFiles,
                        source: source, style: packStyle?.id, title: nil, to: .zenodo(sandbox: nil, token: token)),
                in: .share)
        } catch { messages[.share] = PickerWords.text(.settingsReadFailed) }
    }

    /// Return's action: the pack on the clipboard, ready for ⌘V in any app.
    /// A reading list alone goes as formatted text; with files, as the zip or folder.
    func copyPack() {
        guard let source = packSource, let filename = model?.words.referencesFilename, !busy else { return }
        let text = packIsText
        let folder = text || packFolder
        // One staged pack at a time: the one on the clipboard now, or the one being written.
        discardStagedPack()
        let base = Self.shareStaging.appendingPathComponent(UUID().uuidString, isDirectory: true)
        do { try FileManager.default.createDirectory(at: base, withIntermediateDirectories: true) } catch {
            messages[.share] = PickerWords.text(.requestFailed)
            return
        }
        stagedPack = base
        let url = base.appendingPathComponent(folder ? filename : filename + ".zip")
        pendingCopy = (url, text, NSPasteboard.general.changeCount)
        run(packWork(source, destination: url, folder: folder), in: .share)
    }

    /// Where copied packs wait to be pasted; cleared at launch, so none outlive the session before.
    nonisolated private static let shareStaging = FileManager.default.temporaryDirectory
        .appendingPathComponent("Ibis Share", isDirectory: true)

    nonisolated static func clearShareStaging() { try? FileManager.default.removeItem(at: shareStaging) }

    private func discardStagedPack() {
        pendingCopy = nil
        if let stagedPack { try? FileManager.default.removeItem(at: stagedPack) }
        stagedPack = nil
    }

    /// Puts a written pack on the clipboard: the reading list as rich and plain
    /// text, or the pack itself as a file.
    private func finishCopy(_ copy: PendingCopy) {
        let pasteboard = NSPasteboard.general
        // Something copied while the pack was being written is newer: leave it. The pack
        // stays in the report below, to copy, share or reveal from there.
        guard pasteboard.changeCount == copy.changeCount else { return }
        guard copy.text else { return copyFile(copy.url.path) }
        // The engine's reading list names (service/share.rs).
        let html = try? String(contentsOf: copy.url.appendingPathComponent("Reading list.html"), encoding: .utf8)
        let plain = try? String(contentsOf: copy.url.appendingPathComponent("Reading list.txt"), encoding: .utf8)
        guard html != nil || plain != nil else {
            messages[.share] = PickerWords.text(.requestFailed)
            return
        }
        pasteboard.clearContents()
        var wrote = false
        if let html { wrote = pasteboard.setString(html, forType: .html) }
        if let plain { wrote = pasteboard.setString(plain, forType: .string) || wrote }
        messages[.share] = wrote ? model?.words.listCopied : PickerWords.text(.requestFailed)
    }

    func citationStyles(matching query: String) async throws -> [SettingsCatalogueOption] {
        try await engine.citationFormats(matching: query)
    }

    private func openDocument(_ path: String) {
        guard !path.isEmpty else { return }
        if !NSWorkspace.shared.open(URL(fileURLWithPath: path)) {
            messages[section] = PickerWords.text(.requestFailed)
        }
    }

    /// The pack itself on the clipboard, so ⌘V attaches it in Mail or Messages
    /// and pastes it in Finder.
    func copyFile(_ path: String) {
        messages[.share] = FileSharingPicker.copy(URL(fileURLWithPath: path))
            ? model?.words.fileCopied : PickerWords.text(.requestFailed)
    }

    func reveal(_ path: String) {
        guard !path.isEmpty else { return }
        NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
    }

    private func run(_ work: HomeWork, in section: HomeSection? = nil, checkOnlineAfterChoosing: Bool = false,
                     onReport: ((HomeReport) -> Void)? = nil) {
        guard !busy else { return }
        let destination = section ?? self.section
        reviewing = nil
        busy = true
        job = nil
        messages[destination] = nil
        let source: URL?
        switch work {
        case .copyCitation where destination == .library,
             .reviewBibliography where destination == .library,
             .openReference where destination == .library,
             .libraryChange:
            source = nil
        default:
            source = libraryFile
        }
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
                                       checkOnlineAfterChoosing: checkOnlineAfterChoosing, onReport: onReport)
                        return
                    }
                    self?.job = answer
                }
                throw LinkError.changed
            } catch {
                guard !Task.isCancelled, let self else { return }
                messages[destination] = problem(error)
                if destination == .thisDocument, document == nil { messages[self.section] = messages[destination] }
                end(section: destination)
            }
        }
    }

    private func complete(_ answer: HomeJobState, work: HomeWork, section destination: HomeSection,
                          checkOnlineAfterChoosing: Bool,
                          onReport: ((HomeReport) -> Void)?) {
        guard let result = answer.result else {
            messages[destination] = answer.status
            if destination == .thisDocument, document == nil { messages[section] = answer.status }
            end(section: destination)
            return
        }
        switch result {
        case let .document(next):
            if destination == .thisDocument { section = .thisDocument }
            setDocument(next)
        case let .report(report):
            if let append = report.projectAppend { didAppendProject?(append) }
            if let undo = report.undo {
                receipt = ChangeReceipt(text: undo.text, undo: .manuscript(undo))
            }
            if case let .share(nil, folder, numbered, pdfs, files, source, style) = work {
                guard sharing, source == packSource, pdfs == includeAttachments, files == includeReferenceFiles,
                      folder == packFolder, numbered == self.numbered, style == packStyle?.id else { break }
                packSummary = report.note
            }
            if let copy = pendingCopy, report.saved == copy.url.path {
                pendingCopy = nil
                reports[destination] = report
                finishCopy(copy)
            } else {
                reports[destination] = report
                onReport?(report)
                if destination == .thisDocument {
                    switch work {
                    case .openDocument, .checkDocument:
                        pendingBibliography = (destination, items(in: destination))
                    default: break
                    }
                }
            }
        case let .cited(groups, message):
            self.groups = groups
            if groups.isEmpty { messages[destination] = message }
            else { pendingBibliography = (destination, citedReferences.map(\.item)) }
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
        case let .libraryChanged(item):
            if let item { librarySelection = item }
            messages[destination] = answer.status
            referenceRevision &+= 1
            readLibrary()
        case let .library(message, path):
            let file = URL(fileURLWithPath: path)
            libraryFile = file
            overview = nil
            referenceSearch = nil
            useLibrary(file)
            if addingReference { referenceTarget = file.lastPathComponent }
            receipt = nil
            messages[destination] = message
        }
        if case .checkLibrary = work, case let .report(report) = result {
            end(section: destination, reviewing: report)
            return
        }
        end(section: destination)
        if checkOnlineAfterChoosing, case let .document(next) = result {
            run(.checkDocument(path: next.path), in: destination)
        } else if let pending = pendingBibliography.take(), !busy, !pending.items.isEmpty {
            run(.reviewBibliography(items: pending.items, style: style?.id), in: pending.section)
        } else if document == nil || section == .cited {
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
        busy = false
        job = nil
        task = nil
        if let report, let fixes = report.fixes, !fixes.isEmpty, let path = report.fixesFile {
            preview(in: destination) {
                .fix(apply: $0, capitals: nil, documents: nil, files: nil, journals: nil, keys: nil, path: path, pdfs: nil, set: fixes, sort: nil)
            }
        } else if let pendingDocument {
            self.pendingDocument = nil
            open(pendingDocument.url, checkOnline: pendingDocument.checkOnline)
        } else if !pendingLibraryFiles.isEmpty {
            let paths = pendingLibraryFiles
            pendingLibraryFiles.removeAll()
            changeLibrary(.importFiles(paths: paths))
        } else if let pendingCitedScope {
            self.pendingCitedScope = nil
            showCited(sinceOpening: pendingCitedScope)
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
        panel.nameFieldStringValue = ext.map { name + "." + $0 } ?? name
        if let ext { panel.allowedContentTypes = [UTType(filenameExtension: ext) ?? .data] }
        panel.beginSheetModal(for: window.attachedSheet ?? window) { result in
            if result == .OK, let url = panel.url { save(url) }
        }
    }

    private func clearShareReport() {
        packSummary = nil
        reports[.share] = nil
        messages[.share] = nil
    }

    private func stem(_ name: String) -> String { (name as NSString).deletingPathExtension }

    // MARK: Recent documents

    private func setDocument(_ document: HomeDocument) {
        if let path = receipt?.document, path != document.path { receipt = nil }
        self.document = document
        reports[.thisDocument] = nil
        bibliographies[.thisDocument] = nil
        remember(URL(fileURLWithPath: document.path))
        clearShareReport()
    }

    /// The system's recent documents that the window can open.
    private static func recents() -> [URL] {
        NSDocumentController.shared.recentDocumentURLs.filter(\.isFileURL)
    }

    private func remember(_ url: URL) {
        // Review captures open invented documents; keep them out of the person's recents.
        if ReviewState.requested == nil { noteRecentDocument(url) }
        recentDocuments = [url] + Self.recents().filter { $0.standardizedFileURL != url.standardizedFileURL }
    }

    private func ext(_ format: HomeExportFormat) -> String {
        switch format {
        case .bibtex: "bib"
        case .ris: "ris"
        case .cslJson: "json"
        case .csv: "csv"
        case .citationCff: "cff"
        case .readingListHtml: "html"
        case .readingListMarkdown: "md"
        case .readingListText: "txt"
        }
    }

    private func problem(_ error: Error) -> String {
        (error as? LocalizedError)?.errorDescription ?? PickerWords.text(.requestFailed)
    }
}

extension BibRequest {
    /// The `.bib` file the request reads or changes.
    var path: String {
        switch self {
        case let .check(path), let .undo(path, _): path
        case let .fix(_, _, _, _, _, _, path, _, _, _): path
        case let .replace(_, _, _, path, _): path
        case let .merge(_, _, path): path
        case let .add(_, _, path, _): path
        case let .extract(_, _, path, _): path
        }
    }
}
