import AppKit
import CIbisNative
import Combine
import PDFKit
import SwiftUI

@MainActor
final class PreviewReader: ObservableObject {
    enum Sidebar: String, CaseIterable { case contents, pages, highlights, matches }

    @Published private(set) var document: PreviewDocumentInfo?
    @Published private(set) var error: String?
    private(set) var openFailure: PreviewFailure?
    @Published private(set) var words: [String: String] = [:]
    @Published private(set) var outline: [PdfRenderBookmark] = []
    @Published private(set) var outlineInferred = false
    // The destination belongs to the session, even when scrolling back to a cached page.
    @Published private(set) var citeLabel: String?
    @Published private(set) var pageInfo: [Int: PreviewPageInfo] = [:]
    @Published private(set) var screen: PreviewWireScreen?
    @Published private(set) var jump: PreviewCanvasJump?
    @Published private(set) var matches: [PreviewWireHit] = []
    @Published private(set) var searchFailure: String?
    @Published private var pendingField: String?
    private var pointer: UUID?
    private var waiting: PreviewAction?
    private var turns: Task<Void, Never>?
    private var pendingTurns = 0
    private var findQuestion: UInt64?
    private var editNumber = 0
    var current: PreviewPlace { screen.map { PreviewPlace($0.place) } ?? document?.openAt ?? PreviewPlace(page: 1) }
    var currentMatch: Int? { screen?.active.map(Int.init) }
    var searching: Bool { searchFailure == nil && screen?.more != nil }
    var matchLabel: String { screen?.matches ?? "" }
    var selection: PreviewWireSelection? { screen?.selection }
    var pickerPage: PickerReaderPage? {
        guard pendingTurns == 0, pointer == nil, actTask == nil else { return nil }
        return screen?.reader
    }
    var pages: String {
        get { pendingField ?? screen?.field ?? "" }
        set {
            revision = nil
            pendingField = newValue
            editNumber += 1
            let edit = editNumber
            enqueue { reader, doc in
                defer { if reader.editNumber == edit { reader.pendingField = nil } }
                guard let number = reader.screen?.number else { return }
                try await reader.update(.field(screen: number, text: newValue), in: doc)
            }
        }
    }
    @Published private(set) var citation: String?
    @Published private(set) var correction: String?
    @Published private(set) var formatting = false
    @Published private(set) var copied = false
    private var revision: String?
    var pickerUpdates: AnyCancellable?
    private var citationTask: Task<Void, Never>?
    private var feedbackTask: Task<Void, Never>?
    private var announcedCitation: String?
    var editingPages = false {
        didSet { if oldValue && !editingPages { dismissPages() } }
    }
    /// Goes up when Cite needs something typed there.
    @Published private(set) var pagesWanted = 0
    @Published private(set) var savedMarks: [PreviewWireHighlight] = []
    @Published private(set) var status: String?
    @Published var sidebar: Sidebar = .contents
    @Published var columns: NavigationSplitViewVisibility = .all
    var fittedScale: CGFloat = 1
    var zoom: PreviewCanvasZoom {
        get { screen?.zoom.map { .scale(CGFloat($0) / 1000) } ?? .fitWidth }
        set {
            let factor: UInt64? = switch newValue {
            case .fitWidth: nil
            case .actualSize: 1000
            case .scale(let value): UInt64((value * 1000).rounded())
            }
            send(.zoom(factor: factor))
        }
    }
    @Published var query = ""
    @Published var showFind = false
    weak var findField: NSTextField?
    /// The pages, which take the keyboard back when the find field goes.
    weak var pagesView: PreviewDocumentView?
    /// Closing Go to Page also ends the search for a page.
    @Published var showGo = false { didSet { if oldValue, !showGo { pageLookupTask?.cancel() } } }
    @Published var printed = "" {
        didSet { if printed != oldValue { goChoices = nil } }
    }
    /// Which pages the number in the page field could mean, when it is not one page.
    @Published private(set) var goChoices: PreviewWirePageChoices?

    let client: PreviewClient
    private(set) var request: PreviewOpenRequest?
    let initialQuery: String?
    let titleHint: String
    private let connectedPicker: () -> Bool
    /// The picker has the citation: it goes on to its own Return, or back to its search.
    var citeAdded: (PreviewWireNext) -> Void
    private var openTask: Task<Void, Never>?
    private var pageLookupTask: Task<Void, Never>?
    var sharing = FileSharingPicker()
    private var searchTask: Task<Void, Never>?
    private var outlineTask: Task<Void, Never>?
    private var pageTask: Task<Void, Never>?
    private var selectTask: Task<Void, Never>?
    @Published var linking: PreviewLinkState?
    private var resumesAfterLink = false
    private var marksTask: Task<Void, Never>?
    private var actTask: Task<Void, Never>?
    private var readTask: Task<Void, Never>?
    @Published private var keys: [PreviewClient.Shortcut] = []
    private var nextJump = 0
    private var compactOpening = false
    var didOpen: ((PreviewDocumentInfo) -> Void)?
    /// Quick Look has no page field, so its window asks.
    var asksInWindow: (() -> Void)?
    weak var window: NSWindow?

    init(client: PreviewClient, request: PreviewOpenRequest, title: String = "", find: String? = nil,
         connectedPicker: @escaping () -> Bool = { false }, citeAdded: @escaping (PreviewWireNext) -> Void = { _ in }) {
        self.client = client
        self.request = request
        titleHint = title
        initialQuery = find
        self.connectedPicker = connectedPicker
        self.citeAdded = citeAdded
    }

    var title: String {
        let name = document?.title ?? openFailure?.title ?? titleHint
        return name.isEmpty ? word("window") : name
    }

    func word(_ key: String, _ values: [(String, String)] = []) -> String {
        let id = "preview-" + key
        let template = words[id] ?? SettingsDeclaration.text(id)
        return values.reduce(template) { text, value in
            text.replacingOccurrences(of: "{" + value.0 + "}", with: value.1)
        }
    }

    var isReady: Bool { document != nil }
    var canCite: Bool { screen?.canCite == true }
    var canSubmit: Bool { canCite && (revision != nil || document?.reference == nil || screen?.submit == .resume) }
    var canRetry: Bool { request != nil && openFailure?.retry == true }
    /// The sidebar names only the lists that hold something.
    func offers(_ section: Sidebar) -> Bool {
        switch section {
        case .contents, .pages: true
        case .highlights: !savedMarks.isEmpty
        case .matches: showFind && !query.isEmpty
        }
    }
    var marks: [Int: [PreviewCanvasMark]] {
        var result: [Int: [PreviewCanvasMark]] = [:]
        for (index, hit) in matches.enumerated() {
            let color = currentMatch == index ? "#ff8000" : nil
            result[Int(hit.place.page), default: []].append(contentsOf: hit.rects.map {
                PreviewCanvasMark(color: color, rect: $0.canvas)
            })
        }
        if currentMatch == nil, let hit = document?.anchor.hit {
            result[Int(hit.place.page), default: []].append(contentsOf: hit.rects.map { PreviewCanvasMark(rect: $0.canvas) })
        }
        for mark in savedMarks {
            for place in mark.places {
                result[Int(place.page), default: []]
                    .append(contentsOf: place.rects.map { PreviewCanvasMark(color: mark.color, rect: $0.canvas) })
            }
        }
        return result
    }
    var selectionMarks: [Int: [CGRect]] {
        Dictionary(grouping: selection?.rectsByPage ?? [], by: { Int($0.page) })
            .mapValues { $0.flatMap { $0.rects.map(\.canvas) } }
    }

    func open(compact: Bool = false) {
        guard openTask == nil, !isReady, let request else { return }
        // The live offer belongs only to this opening, never to Retry.
        if case .quote = request.target { self.request = nil }
        compactOpening = compact
        openFailure = nil
        error = nil
        status = nil
        openTask = Task { [weak self, client, request] in
            async let opening = client.open(request)
            let loadedWords = (try? await client.words()) ?? [:]
            if !Task.isCancelled { self?.words = loadedWords }
            do {
                let document = try await opening
                guard let self, !Task.isCancelled else {
                    await client.close(document.doc)
                    return
                }
                self.openTask = nil
                self.setDocument(document, compact: compact)
                self.didOpen?(document)
                guard self.document != nil else { return }
                self.status = document.passage
                if let choose = document.choose {
                    if compact || choose.choices.isEmpty {
                        self.status = choose.message
                    } else {
                        self.printed = request.printed ?? ""
                        self.goChoices = choose
                        self.showGo = true
                    }
                }
                if !compact {
                    self.loadOutline()
                }
                self.loadMarks()
                self.applyOpen(request, find: self.initialQuery, reopening: false)
                if document.linkLabel != nil { self.act(.restoreLink) }
            } catch {
                guard let self, !Task.isCancelled else { return }
                self.openTask = nil
                self.openFailure = error as? PreviewFailure
                self.error = previewError(error)
            }
        }
        readKeys()
    }

    func readKeys() {
        Task { [weak self, client] in
            guard let keys = try? await client.keys(), let self else { return }
            self.keys = keys
        }
    }

    func close() {
        openTask?.cancel()
        openTask = nil
        searchTask?.cancel()
        pageLookupTask?.cancel()
        outlineTask?.cancel()
        pageTask?.cancel()
        turns?.cancel()
        turns = nil
        cancelSelection()
        searchTask = nil
        findQuestion = nil
        stopReading()
        marksTask?.cancel()
        citationTask?.cancel()
        pickerUpdates = nil
        feedbackTask?.cancel()
        linking?.cancel()
        linking = nil
        resumesAfterLink = false
        if let document {
            Task { [client] in await client.close(document.doc) }
        }
        screen = nil
        pendingField = nil
        document = nil
    }

    func setDocument(_ document: PreviewDocumentInfo, compact: Bool) {
        if let old = self.document, old.doc != document.doc { close() }
        compactOpening = compact
        pageInfo = [:]
        matches = []
        savedMarks = []
        outline = []
        self.document = document
        citeLabel = document.first?.citeLabel
        if let first = document.first { pageInfo[first.page] = first }
        send(.show)
        if compact, pageInfo[current.page] == nil, request?.peek != nil {
            let number = current.page
            pageTask = Task { [weak self] in _ = try? await self?.page(number, in: document.doc) }
        }
    }

    func needsDocument(_ incoming: PreviewDocumentInfo, fromPicker: Bool) -> Bool {
        document?.handleKey != incoming.handleKey || document?.doc.generation != incoming.doc.generation
            || (fromPicker && !connectedPicker())
    }

    func applyOpen(_ request: PreviewOpenRequest, find: String?, reopening: Bool) {
        if reopening || request.asksPage { endPassage() }
        if reopening, let anchor = request.handoff {
            pageLookupTask?.cancel()
            stopReading()
            document?.anchor = anchor
            move(to: PreviewPlace(anchor.place))
            if !query.isEmpty, find == nil { self.find(query) }
        }
        if let find, !find.isEmpty {
            query = find
            showFind = true
            self.find(find, moveToFirst: request.handoff == nil)
        } else if reopening, request.handoff == nil, let printed = request.printed {
            self.printed = printed
            goToPrinted()
        }
        if request.asksPage {
            askPages(document?.passage ?? PickerWords.text(.readerPrintedTip))
        }
    }

    /// Zotero can be slow or closed. The PDF reads the same without its marks.
    private func loadMarks() {
        guard let document else { return }
        marksTask = Task { [weak self, client] in
            guard let marks = try? await client.highlights(document.doc),
                  !Task.isCancelled, let self, self.document?.doc == document.doc else { return }
            self.savedMarks = marks
            self.send(.show)
            if marks.isEmpty, self.sidebar == .highlights { self.sidebar = .pages }
        }
    }

    private func loadOutline() {
        guard let document else { return }
        outlineTask = Task { [weak self, client] in
            guard let outline = try? await client.outline(document.doc), !Task.isCancelled,
                  let self, self.document?.doc == document.doc else { return }
            self.outline = outline.entries
            self.outlineInferred = outline.inferred
            if outline.entries.isEmpty, self.sidebar == .contents { self.sidebar = .pages }
        }
    }

    func page(_ number: Int, in doc: PreviewDocumentHandle) async throws -> PreviewCanvasPage {
        let value = try await client.page(number, in: doc)
        try Task.checkCancellation()
        if document?.doc == doc {
            if revision == nil, citeLabel != value.citeLabel { citeLabel = value.citeLabel }
            if pageInfo[number] != value { pageInfo[number] = value }
            send(.show)
        }
        return value.canvas
    }

    func thumbnail(_ number: Int, in doc: PreviewDocumentHandle, backingScale: CGFloat, edge: CGFloat = 78,
                   prefetch: Bool = true) async throws -> CGImage {
        let page: PreviewCanvasPage
        if let known = pageInfo[number] {
            page = known.canvas
        } else {
            page = try await self.page(number, in: doc)
        }
        let longestSide = max(page.size.width, page.size.height)
        let scale = max(1, min(16000, Int(edge * min(2, backingScale) * 1000 / max(1, longestSide))))
        let width = max(1, Int((page.size.width * CGFloat(scale) / 1000).rounded()))
        let height = max(1, Int((page.size.height * CGFloat(scale) / 1000).rounded()))
        let side = PreviewCanvasTileRequest.side
        if width <= side, height <= side {
            return try await client.tile(PreviewCanvasTileRequest(page: number, scale: scale, x: 0, y: 0,
                width: width, height: height, prefetch: prefetch), in: doc)
        }
        // A page as wide as Peek takes several tiles, drawn into one picture.
        guard let picture = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
                                      space: CGColorSpaceCreateDeviceRGB(),
                                      bitmapInfo: CGImageAlphaInfo.noneSkipFirst.rawValue) else {
            throw PreviewClientError.invalidTile
        }
        for y in stride(from: 0, to: height, by: side) {
            for x in stride(from: 0, to: width, by: side) {
                let across = min(side, width - x), down = min(side, height - y)
                let tile = try await client.tile(PreviewCanvasTileRequest(page: number, scale: scale, x: x, y: y,
                    width: across, height: down, prefetch: prefetch), in: doc)
                picture.draw(tile, in: CGRect(x: x, y: height - y - down, width: across, height: down))
            }
        }
        guard let image = picture.makeImage() else { throw PreviewClientError.invalidTile }
        return image
    }

    // Immediate inputs must reach this document in order. Long jobs (find,
    // rendering and actions) return through the same queue for their Show.
    @discardableResult
    private func enqueue(_ work: @escaping @MainActor (PreviewReader, PreviewDocumentHandle) async throws -> Void) -> Task<Void, Never>? {
        guard let doc = document?.doc else { return nil }
        pendingTurns += 1
        turns = Task { [weak self, turns] in
            await turns?.value
            guard let self else { return }
            defer { pendingTurns -= 1 }
            guard !Task.isCancelled, document?.doc == doc else { return }
            do { try await work(self, doc) }
            catch { if !Task.isCancelled, document?.doc == doc { status = previewError(error) } }
        }
        return turns
    }

    private func send(_ input: PreviewWireInput) {
        enqueue { reader, doc in try await reader.update(input, in: doc) }
    }

    private func update(_ input: PreviewWireInput, in doc: PreviewDocumentHandle, formatted: Bool = false) async throws {
        let next = try await client.place(input, in: doc)
        guard !Task.isCancelled, document?.doc == doc else { return }
        let old = screen
        if next.search != old?.search {
            matches.removeAll()
            searchFailure = nil
            findQuestion = nil
            searchTask?.cancel()
        }
        if old?.place.page != next.place.page { stopReading() }
        screen = next
        if old?.place != next.place, input != .scroll(place: next.place) {
            nextJump += 1
            jump = PreviewCanvasJump(place: current.canvas, revision: nextJump)
        }
        if next.showMatches && old?.showMatches != true { sidebar = .matches }
        if next.review && old?.review != true { columns = .all }
        if !next.showMatches && sidebar == .matches && !next.hasHits { sidebar = .pages }
        if next.active != old?.active { announce(next.matches) }
        if case .field = input { refreshCitation() }
        else if !formatted && (old?.number != next.number || old?.field != next.field || old?.canCite != next.canCite ||
            old?.selection != next.selection || old?.reader != next.reader || old?.submit != next.submit) {
            refreshCitation()
        }
        if let question = next.more, findQuestion != question {
            findQuestion = question
            searchTask = Task { [weak self, client] in
                do {
                    let batch = try await client.find(question, in: doc)
                    guard let self, !Task.isCancelled, self.document?.doc == doc else { return }
                    self.enqueue { reader, doc in
                        guard reader.screen?.search == next.search else { return }
                        reader.matches.append(contentsOf: batch.hits)
                        try await reader.update(.show, in: doc)
                    }
                } catch {
                    guard let self, !Task.isCancelled, self.document?.doc == doc, self.screen?.search == next.search else { return }
                    self.searchFailure = previewError(error)
                }
            }
        }
    }

    func remember(_ point: PreviewCanvasPoint) {
        let place = PreviewPlace(point)
        guard current != place else { return }
        send(.scroll(place: .init(page: UInt64(place.page), y: Int64(place.y))))
    }

    func move(to place: PreviewPlace) {
        enqueue { reader, doc in
            guard let number = reader.screen?.number else { return }
            try await reader.update(.jump(place: .init(page: UInt64(place.page), y: Int64(place.y)), screen: number), in: doc)
        }
    }

    func history(next: Bool) {
        guard let screen else { return }
        send(next ? .forward(screen: screen.number) : .back(screen: screen.number))
    }

    func find(_ value: String, moveToFirst: Bool = false) {
        searchFailure = nil
        searchTask?.cancel()
        send(.find(anchored: !moveToFirst, query: value))
    }

    func closeFind() {
        showFind = false
        query = ""
        find("")
        if let pagesView { window?.makeFirstResponder(pagesView) }
    }

    func goToPrinted() {
        let label = printed.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let document, !label.isEmpty else { return }
        pageLookupTask?.cancel()
        goChoices = nil
        pageLookupTask = Task { [weak self, client] in
            do {
                let found = try await client.goTo(label, in: document.doc)
                guard !Task.isCancelled, let self, self.document?.doc == document.doc,
                      self.printed.trimmingCharacters(in: .whitespacesAndNewlines) == label else { return }
                switch found {
                case .page(let page): self.goTo(page)
                case .choose(let choices):
                    self.goChoices = choices
                    self.showGo = true
                }
            } catch {
                guard !Task.isCancelled, let self, self.document?.doc == document.doc,
                      self.printed.trimmingCharacters(in: .whitespacesAndNewlines) == label else { return }
                status = previewError(error)
            }
        }
    }

    func goTo(_ page: UInt64) {
        move(to: PreviewPlace(page: Int(page)))
        showGo = false
    }

    func chooseMatch(_ index: Int) {
        guard let screen, matches.indices.contains(index) else { return }
        send(.match(index: UInt64(index), screen: screen.number))
    }

    func stepMatch(_ direction: Int) {
        guard let screen, screen.hasHits else { return }
        send(direction > 0 ? .next(screen: screen.number) : .previous(screen: screen.number))
    }

    func readScans() {
        if let screen { send(.scans(screen: screen.number)) }
    }

    private func endPassage() {
        pagesView?.stopTracking()
        setSelection(nil)
    }

    private func cancelSelection() {
        selectTask?.cancel()
        selectTask = nil
        pointer = nil
        waiting = nil
        actTask?.cancel()
        actTask = nil
        if Self.originalReader === self { Self.originalReader = nil; Self.originalID = nil }
    }

    func beginSelection(_ gesture: UUID) {
        cancelSelection()
        pointer = gesture
    }

    func setSelection(_ drag: PreviewCanvasDrag?, gesture: UUID? = nil) {
        if let gesture, gesture != pointer { return }
        let action = gesture == nil ? nil : waiting
        if gesture == nil { pagesView?.stopTracking() }
        cancelSelection()
        status = nil
        selectTask = enqueue { reader, doc in
            defer { if !Task.isCancelled { reader.selectTask = nil } }
            do {
                if let drag { try await reader.client.select(drag, in: doc) }
                else if let screen = reader.screen { _ = try await reader.client.act(.clearSelection, screen: screen, in: doc) }
            } catch {
                if !Task.isCancelled { reader.status = previewError(error) }
            }
            guard !Task.isCancelled else { return }
            try await reader.update(.show, in: doc)
            if reader.selection != nil, let action { reader.act(action) }
            if reader.screen?.quote == true, let summary = reader.words["reader-selection"] { reader.announce(summary) }
        }
    }

    private func handleLink(_ reply: PreviewWireReply, in doc: PreviewDocumentHandle) -> Bool {
        guard document?.doc == doc else { return false }
        if case .linked = reply {
            document?.applyLink(reply, in: doc)
            refreshCitation()
            return true
        }
        guard case .link(let dialog) = reply, dialog.doc == doc.id else { return false }
        if linking == nil {
            linking = PreviewLinkState(dialog, request: { [client] params in
                try await client.requestPreviewLink(params, document: doc)
            }, finish: { [weak self] reply in
                guard let self, self.document?.doc == doc else { return }
                if let reply { self.document?.applyLink(reply, in: doc) }
                if case .linked(_, _, _, let resume, _, _) = reply { self.resumesAfterLink = resume }
                self.send(.show)
                self.linking = nil
            })
        }
        return true
    }

    /// Goes on with the citation that asked for the link, once the sheet closed.
    func linkClosed() {
        refreshCitation()
        guard resumesAfterLink else { return }
        resumesAfterLink = false
        act(.resume)
    }

    var commands: [PreviewWireButton] { screen?.buttons ?? [] }

    func run(_ command: PreviewWireButton) {
        act(command.action)
    }

    func menu() -> NSMenu? {
        guard let doc = document?.doc, let screen else { return nil }
        let menu = NSMenu()
        menu.autoenablesItems = false
        for button in screen.buttons {
            if button.separator { menu.addItem(.separator()) }
            let item = PickerMenuItem(button.title) { [weak self] in
                guard self?.document?.doc == doc, self?.screen?.number == screen.number else { return }
                self?.run(button)
            }
            item.isEnabled = button.enabled
            menu.addItem(item)
        }
        return menu.items.isEmpty ? nil : menu
    }

    func refreshCitation(keepingText: Bool = false) {
        citationTask?.cancel()
        citationTask = nil
        revision = nil
        if let correction, status == correction { status = nil }
        correction = nil
        if !keepingText { citation = nil }
        formatting = false
        guard let document, document.reference != nil, let screen, screen.canCite else { return }
        citationTask = Task { [weak self, client] in
            let progress = Task { [weak self] in
                try? await Task.sleep(for: .milliseconds(250))
                if !Task.isCancelled { self?.formatting = true }
            }
            defer {
                progress.cancel()
                if !Task.isCancelled { self?.formatting = false }
            }
            do {
                try await Task.sleep(for: .milliseconds(80))
                let reply = try await client.act(.cite, screen: screen, preview: true, in: document.doc)
                guard !Task.isCancelled, let self, self.document?.doc == document.doc,
                      self.screen?.number == screen.number else { return }
                // Formatting can establish the printed labels for the first time.
                await self.enqueue { reader, doc in
                    try await reader.update(.show, in: doc, formatted: true)
                }?.value
                guard !Task.isCancelled, self.document?.doc == document.doc,
                      self.screen?.number == screen.number else { return }
                if case .effect(let relabeled, .page(let problem)) = reply {
                    self.relabel(relabeled)
                    self.citation = nil
                    self.correction = problem
                } else {
                    self.showCitation(reply)
                }
            } catch {
                if !Task.isCancelled {
                    self?.citation = nil
                    self?.correction = previewError(error)
                }
            }
        }
    }

    private func relabel(_ pages: [PreviewWirePageReply]) {
        if let page = pages.first { citeLabel = page.citeLabel }
        for page in pages.map(PreviewPageInfo.init) { pageInfo[page.page] = page }
    }

    private func showCitation(_ reply: PreviewWireReply) {
        guard case .citation(let label, let relabeled, let revision, let text) = reply else { return }
        relabel(relabeled)
        citeLabel = label
        self.revision = revision
        citation = text
        if announcedCitation != text {
            announcedCitation = text
            announce(text)
        }
    }

    private func announce(_ text: String) {
        guard !text.isEmpty, !compactOpening, let window, window.isKeyWindow else { return }
        NSAccessibility.post(element: window, notification: .announcementRequested,
            userInfo: [.announcement: text, .priority: NSAccessibilityPriorityLevel.medium.rawValue])
    }

    private func askPages(_ problem: String) {
        status = problem
        pagesWanted += 1
    }

    func cite() { act(.cite) }

    func dismissPages() {
        if let screen, screen.submit == .resume { send(.dismiss(screen: screen.number)) }
    }

    func submitPages() {
        if let screen { act(screen.submit) }
    }

    private func stopReading() {
        readTask?.cancel()
        readTask = nil
        if status == word("reading") { status = nil }
    }

    func act(_ action: PreviewAction) {
        guard let doc = document?.doc, actTask == nil, linking == nil else { return }
        if pointer != nil {
            if waiting == nil { waiting = action }
            return
        }
        let reviewed = revision
        let edit = editNumber
        if action == .readPage {
            stopReading()
            status = word("reading")
        }
        let task = Task { [weak self, client, turns, connectedPicker, citeAdded] in
            await turns?.value
            guard let self, !Task.isCancelled, document?.doc == doc else { return }
            defer {
                if !Task.isCancelled {
                    if action == .readPage { stopReading() } else { actTask = nil }
                }
            }
            guard let shown = screen, edit == editNumber else { return }
            if let button = shown.buttons.first(where: { $0.action == action }), !button.enabled { return }
            do {
                if action == .useOriginal || action == .compareTranslation {
                    if let id = shown.selection?.id { try await twoLanguages(action, id: id) }
                    return
                }
                let primary = action == .cite && document?.reference != nil
                if primary {
                    await citationTask?.value
                    guard !Task.isCancelled, document?.doc == doc, screen?.number == shown.number,
                          shown.field == screen?.field, reviewed == nil || reviewed == revision else { return }
                    if revision == nil, let problem = correction {
                        if let asksInWindow { asksInWindow() } else { askPages(problem) }
                        return
                    }
                    guard revision != nil else { return }
                }
                let reply = try await client.act(action, screen: shown, revision: primary ? revision : nil, in: doc)
                // A citation already staged belongs to the picker even if the window closed.
                if case .effect(_, .added(let next, _)) = reply, connectedPicker() { citeAdded(next) }
                guard !Task.isCancelled, document?.doc == doc, screen?.number == shown.number, edit == editNumber else { return }
                await enqueue { reader, doc in try await reader.update(.show, in: doc) }?.value
                guard !Task.isCancelled, document?.doc == doc, edit == editNumber else { return }
                if handleLink(reply, in: doc) { return }
                if case .citation = reply { showCitation(reply); return }
                guard case .effect(let relabeled, let effect) = reply else { return }
                relabel(relabeled)
                if case .none = effect, action == .zotero {
                    status = word("error-unavailable")
                } else if case .page(let problem) = effect {
                    guard screen?.submit == .resume else { return }
                    if let asksInWindow { asksInWindow() } else { askPages(problem) }
                } else {
                    await perform(effect)
                    if case .added = effect { refreshCitation() }
                }
            } catch {
                guard !Task.isCancelled, document?.doc == doc, screen?.number == shown.number else { return }
                let message = previewError(error)
                status = message
                announce(message)
                send(.show)
            }
        }
        if action == .readPage { readTask = task } else { actTask = task }
    }

    func opensFullPreview(_ event: NSEvent) -> Bool {
        let modifiers = event.modifierFlags.intersection([.option, .shift, .command, .control])
        let character = event.keyCode == 76 ? "\r" : event.shortcutCharacter
        return openKey?.matches(character, modifiers: modifiers) == true
    }

    /// The key that opens the paper in its own window.
    var openKey: PickerActionKey? { PickerActionKey(keys.first { $0.id == "open-preview" }?.key) }

    private func textView(_ text: String, title: String) -> (NSScrollView, NSTextView) {
        let scroll = NSTextView.scrollableTextView()
        scroll.frame.size = NSSize(width: 420, height: 260)
        let field = scroll.documentView as! NSTextView
        field.isRichText = false
        field.isEditable = false
        field.isSelectable = true
        field.string = text
        field.setAccessibilityLabel(title)
        return (scroll, field)
    }

    // A Reader owns the selection. Keep neither its PDF nor its words alive.
    private static weak var originalReader: PreviewReader?
    private static var originalID: UInt64?

    private func checkedPassage(_ id: UInt64, original: Fingerprint? = nil) async throws -> PreviewWireParallelPassage? {
        guard let document, let screen, selection?.id == id, window != nil else { return nil }
        let reply = try await client.act(original == nil ? .useOriginal : .compareTranslation,
                                         screen: screen, original: original, in: document.doc)
        send(.show)
        guard !Task.isCancelled, self.document?.doc == document.doc, selection?.id == id,
              case .parallel(let value) = reply else { return nil }
        return value
    }

    private func twoLanguages(_ action: PreviewAction, id: UInt64) async throws {
        if action == .useOriginal {
            guard try await checkedPassage(id) != nil else { return }
            Self.originalReader = self
            Self.originalID = id
            status = word("original-ready")
            announce(word("original-ready"))
            return
        }
        guard let reader = Self.originalReader, let first = Self.originalID,
              let original = try await reader.checkedPassage(first) else {
            status = word("original-needed")
            return
        }
        guard let translation = try await checkedPassage(id, original: original.revision), let window else { return }
        guard reader.selection?.id == first else { status = word("original-needed"); return }

        let alert = NSAlert()
        alert.messageText = word("two-languages")
        let stack = NSStackView()
        stack.orientation = .vertical
        for part in [original, translation] {
            let (scroll, _) = textView(part.source + "\n\n" + part.text, title: part.source)
            scroll.translatesAutoresizingMaskIntoConstraints = false
            scroll.widthAnchor.constraint(equalToConstant: 420).isActive = true
            scroll.heightAnchor.constraint(equalToConstant: 145).isActive = true
            stack.addArrangedSubview(scroll)
        }
        stack.frame.size = stack.fittingSize
        alert.accessoryView = stack
        alert.addButton(withTitle: word("show-original"))
        alert.addButton(withTitle: word("show-translation"))
        alert.addButton(withTitle: SettingsDeclaration.text("onboarding-card-close")).keyEquivalent = "\u{1b}"
        let originalDoc = reader.document?.doc, translationDoc = document?.doc
        let target: PreviewReader
        let selected: UInt64
        switch await alert.beginSheetModal(for: window) {
        case .alertFirstButtonReturn: (target, selected) = (reader, first)
        case .alertSecondButtonReturn: (target, selected) = (self, id)
        default: return
        }
        guard !Task.isCancelled, reader.document?.doc == originalDoc, document?.doc == translationDoc else { return }
        guard let checked = try await target.checkedPassage(selected) else { status = word("original-needed"); return }
        target.move(to: PreviewPlace(checked.place))
        target.window?.makeKeyAndOrderFront(nil)
    }

    /// The page's words, to read and copy.
    private func showPageText(_ text: String, scanned: Bool) async {
        let alert = NSAlert()
        alert.messageText = word(scanned ? "review-scan" : "page-text")
        let (scroll, editor) = textView(text, title: alert.messageText)
        alert.accessoryView = scroll
        alert.window.initialFirstResponder = editor
        guard let window else { return }
        // On its own window, as every other question of the reader.
        await alert.beginSheetModal(for: window)
    }

    var writeCopy: (String, String?, String?) -> Bool = { text, html, rtf in
        let token = ibis_native_begin(false)
        return withUtf8(text) { text in withUtf8(html) { html in withUtf8(rtf) { rtf in
            ibis_native_write(token, text, html, rtf, false, false) != 0
        } } }
    }

    private func perform(_ effect: PreviewEffect) async {
        switch effect {
        case .print(let lease, let path):
            guard let doc = document?.doc else { return }
            printPDF(at: URL(fileURLWithPath: path))
            await client.release(lease, in: doc)
        case .pageText(let scanned, let text):
            await showPageText(text, scanned: scanned)
        case .copy(let html, let notice, let rtf, let text):
            if writeCopy(text, html, rtf) {
                status = notice
                self.copied = true
                feedbackTask?.cancel()
                feedbackTask = Task { [weak self] in
                    try? await Task.sleep(for: .seconds(1.5))
                    if !Task.isCancelled { self?.copied = false }
                }
                announce(notice ?? word("copied"))
            }
        case .added(_, let notice):
            status = notice
        case .uri(let uri):
            if let url = URL(string: uri) { NSWorkspace.shared.open(url) }
        case .file(let name, let path):
            let url = URL(fileURLWithPath: path)
            if let view = window?.contentView, let doc = document?.doc {
                sharing.show([url], relativeTo: CGRect(x: view.bounds.midX, y: view.bounds.maxY - 40, width: 1, height: 1),
                             of: view) { [weak self] in
                    if self?.document?.doc == doc { self?.offerSave(url, name: name) }
                }
            }
        case .none, .page: break
        }
    }

    private func offerSave(_ file: URL, name: String) {
        guard let window, let doc = document?.doc else { return }
        let panel = NSSavePanel()
        let confirmation = SaveConfirmation()
        panel.delegate = confirmation
        panel.nameFieldStringValue = name
        panel.beginSheetModal(for: window) { [weak self] response in
            guard self?.document?.doc == doc, response == .OK, let destination = panel.url else { return }
            do {
                try Data(contentsOf: file).write(to: destination, options: confirmation.confirmed(destination) ? .atomic : .withoutOverwriting)
            } catch {
                self?.status = pickerError(error)
            }
        }
    }

    private func printPDF(at url: URL) {
        // PDFKit may read pages lazily while the panel is open. Own the bytes
        // so this job remains valid if the engine retires the staged file.
        // The print info is never nil: PDFKit then makes a job without a
        // print session, and opening its panel crashes the app.
        guard let data = try? Data(contentsOf: url),
              let pdf = PDFDocument(data: data),
              let operation = pdf.printOperation(for: .shared, scalingMode: .pageScaleDownToFit, autoRotate: true) else {
            status = word("error-print")
            return
        }
        operation.jobTitle = title
        operation.showsPrintPanel = true
        operation.printPanel.options.insert(.showsPageRange)
        withExtendedLifetime((data, pdf)) {
            _ = operation.run()
        }
    }

    func handle(_ event: NSEvent) -> Bool {
        if (window?.firstResponder as? NSTextInputClient)?.hasMarkedText() == true { return false }
        // Return can keep repeating after the answer has cleared the prompt and finished copying.
        if editingPages, event.isARepeat, event.keyCode == 36 || event.keyCode == 76 { return true }
        let modifiers = event.modifierFlags.intersection([.option, .shift, .command, .control])
        if modifiers == .command, event.keyCode == 36 || event.keyCode == 76 { return true }
        if showFind, !showGo, (event.keyCode == 36 || event.keyCode == 76),
           let findField, (window?.firstResponder as? NSTextView)?.delegate === findField,
           modifiers.isEmpty || modifiers == .shift {
            stepMatch(modifiers == .shift ? -1 : 1)
            return true
        }
        if event.keyCode == 53, modifiers.isEmpty {
            if pointer != nil { endPassage(); return true }
            if showGo { showGo = false; return true }
            if screen?.submit == .resume {
                dismissPages()
                if let pagesView { window?.makeFirstResponder(pagesView) }
                return true
            }
            if showFind { closeFind(); return true }
            if selection != nil || selectTask != nil || !canCite { endPassage(); return true }
            return false
        }
        if modifiers == .command, event.shortcutCharacter?.lowercased() == "c",
           (window?.firstResponder as? NSTextView)?.isFieldEditor != true,
           (screen?.quote == true || selectTask != nil) {
            act(.copy)
            return true
        }
        let character = event.keyCode == 76 ? "\r" : event.shortcutCharacter
        guard let key = keys.first(where: {
            PickerActionKey($0.key)?.matches(character, modifiers: modifiers) == true
        }) else { return false }
        return run(key.id, repeating: event.isARepeat)
    }

    /// The commands with a key, for the menu bar. Return and its partners work on the page itself.
    var menuCommands: [PreviewClient.Shortcut] {
        var seen = Set<String>()
        return keys.filter { $0.key.key != "Return" && seen.insert($0.id).inserted }
    }

    @discardableResult
    func run(_ command: String, repeating: Bool = false) -> Bool {
        switch command {
        case "find" where isReady:
            showFind = true
            findField?.selectText(nil)
        case "find":
            if let window {
                let message = error ?? word("loading")
                NSAccessibility.post(element: window, notification: .announcementRequested,
                    userInfo: [.announcement: message, .priority: NSAccessibilityPriorityLevel.medium.rawValue])
            }
        case "next-match": stepMatch(1)
        case "previous-match": stepMatch(-1)
        case "go-to-page": printed = ""; showGo = true
        case "zoom-in": changeZoom(true)
        case "zoom-out": changeZoom(false)
        case "zoom-reset": zoom = .fitWidth
        // A field keeps its own Return, and one held press cites once.
        case "cite-page" where window?.firstResponder === pagesView && canCite:
            if !repeating { cite() }
        case "add-page" where window?.firstResponder === pagesView && canCite && commands.contains(where: { $0.action == .add && $0.enabled }):
            if !repeating { act(.add) }
        case "cite-through-page" where canCite:
            if !repeating { act(.citeThrough) }
        case "sidebar": columns = columns == .detailOnly ? .all : .detailOnly
        case "print" where isReady: act(.print)
        case "back": history(next: false)
        case "forward": history(next: true)
        case "open-preview": break // The key that opened this window does nothing in it.
        default: return false
        }
        return true
    }

    func changeZoom(_ larger: Bool) {
        guard let screen else { return }
        let fit = UInt64(max(1, (fittedScale * 1000).rounded()))
        send(larger ? .larger(factor: fit, screen: screen.number) : .smaller(factor: fit, screen: screen.number))
    }
}

@MainActor
final class PreviewNativeWindow: NSWindow {
    weak var reader: PreviewReader?

    override func sendEvent(_ event: NSEvent) {
        if event.type == .keyDown, attachedSheet == nil {
            if reader?.handle(event) == true { return }
            if event.keyCode == 53, event.modifierFlags.intersection([.command, .option, .control, .shift]).isEmpty,
               (firstResponder as? NSTextInputClient)?.hasMarkedText() != true {
                performClose(nil)
                return
            }
        }
        super.sendEvent(event)
    }
}

@MainActor
final class PreviewWindow: NSWindowController, NSWindowDelegate {
    private(set) var reader: PreviewReader
    private let closed: () -> Void

    init(reader: PreviewReader, closed: @escaping () -> Void) {
        self.reader = reader
        self.closed = closed
        let window = PreviewNativeWindow(contentRect: NSRect(x: 0, y: 0, width: 1000, height: 760),
            styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
            backing: .buffered, defer: false)
        window.reader = reader
        window.keepSize(showing: Self.content(reader))
        window.toolbarStyle = .unified
        window.titleVisibility = .hidden
        window.contentMinSize = NSSize(width: 580, height: 400)
        window.isReleasedWhenClosed = false
        super.init(window: window)
        reader.window = window
        window.delegate = self
        window.center()
    }

    required init?(coder: NSCoder) { nil }

    /// Beside the text it was opened from, with only the page: its contents stay one press away.
    func open(beside text: PickerPlacement.Text) {
        guard let window, let index = PanelPlacement.displayIndex(for: text.window, in: NSScreen.screens.map(\.frame)) else { return }
        reader.columns = .detailOnly
        window.setFrame(PanelPlacement.reading(beside: text.window, line: text.line,
            within: NSScreen.screens[index].visibleFrame, least: window.minSize), display: false)
    }

    private static func content(_ reader: PreviewReader) -> NSViewController {
        let content = NSHostingController(rootView: PreviewRoot(reader: reader))
        content.sizingOptions = []
        content.sceneBridgingOptions = [.title, .toolbars]
        return content
    }

    override func showWindow(_ sender: Any?) {
        super.showWindow(sender)
        window?.makeKeyAndOrderFront(sender)
        reader.open()
    }

    func reuse(from candidate: PreviewWindow, fromPicker: Bool) {
        let incoming = candidate.reader
        guard let document = incoming.document, let request = incoming.request else { return }
        if reader.needsDocument(document, fromPicker: fromPicker) {
            // A document handle belongs to the engine connection that opened it.
            reader.close()
            reader = incoming
            reader.window = window
            (window as? PreviewNativeWindow)?.reader = incoming
            // Content taken from another window keeps that window's title.
            candidate.window?.contentViewController = nil
            window?.keepSize(showing: Self.content(incoming))
        } else {
            reader.applyOpen(request, find: incoming.initialQuery, reopening: true)
            incoming.close()
            incoming.window = nil
        }
        candidate.close()
        showWindow(nil)
    }

    func windowDidBecomeKey(_ notification: Notification) {
        // The picker can close or reopen while the same page stays on screen.
        reader.refreshCitation(keepingText: true)
    }

    func windowWillClose(_ notification: Notification) {
        if reader.window === window { reader.close() }
        closed()
    }
}

private struct PreviewRoot: View {
    @ObservedObject var reader: PreviewReader
    @State private var detailWidth: CGFloat = 0

    var body: some View {
        NavigationSplitView(columnVisibility: $reader.columns) {
            sidebar
                .navigationSplitViewColumnWidth(min: 150, ideal: 210, max: 350)
        } detail: {
            VStack(spacing: 0) {
                if reader.showFind { findBar }
                if let quote = reader.document?.anchor.quote, !quote.isEmpty {
                    Text(quote).font(.callout).textSelection(.enabled).padding(DesignTokens.gapRelated)
                }
                detail
                if reader.isReady { footer }
            }
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { detailWidth = $0 }
            .navigationTitle(reader.title)
        }
        .foldsSidebar($reader.columns, below: 650)
        .sheet(item: $reader.linking, onDismiss: reader.linkClosed) { state in
            PreviewLinkSheet(state: state)
        }
        .toolbar {
            ToolbarItemGroup(placement: .navigation) {
                Button(reader.word("back"), systemImage: "chevron.backward") { reader.history(next: false) }
                    .disabled(reader.screen?.back != true)
                Button(reader.word("forward"), systemImage: "chevron.forward") { reader.history(next: true) }
                    .disabled(reader.screen?.forward != true)
            }
            ToolbarItem(placement: .principal) {
                VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                    Text(reader.title).font(.headline)
                    if detailWidth >= 500, !byline.isEmpty {
                        HStack(spacing: DesignTokens.gapTight) {
                            if let authors = reader.document?.authors { Text(authors) }
                            if let year = reader.document?.year {
                                Text((reader.document?.authors == nil ? "" : "· ") + year).fixedSize()
                            }
                        }
                        .font(.subheadline).foregroundStyle(.secondary)
                    }
                }
                .lineLimit(1).help(byline)
            }
            if reader.isReady {
                ToolbarItemGroup(placement: .primaryAction) {
                    if let count = reader.document?.pages, count > 1, detailWidth >= 440 {
                        position(count)
                    }
                    Button(reader.word("find"), systemImage: "magnifyingglass") {
                        if reader.showFind { reader.closeFind() } else { reader.showFind = true }
                    }
                    if detailWidth >= 650 { zoomMenu }
                    Menu {
                        if detailWidth < 500, !byline.isEmpty { Text(byline) }
                        if let count = reader.document?.pages, count > 1, detailWidth < 440 { position(count) }
                        Button(reader.word("go-to-page"), action: goToPage)
                        if let label = reader.document?.linkLabel {
                            Button(label) { reader.act(.linkReference) }
                        }
                        if detailWidth < 650 { zoomMenu }
                        Divider()
                        ForEach(reader.commands, id: \.action) { command in
                            if command.separator { Divider() }
                            Button(command.title) { reader.run(command) }.disabled(!command.enabled)
                        }
                    } label: {
                        Label(PickerWords.text(.actionsTitle), systemImage: "ellipsis.circle")
                    }
                }
            }
        }
        .popover(isPresented: $reader.showGo) {
            VStack(alignment: .leading) {
                if let page = reader.pageInfo[reader.current.page] {
                    Text(page.indicator)
                    if !page.description.isEmpty { Text(page.description).foregroundStyle(.secondary) }
                }
                TextField(reader.word("go-to-page"), text: $reader.printed).onSubmit(reader.goToPrinted)
                Button(reader.word("go-to-page"), action: reader.goToPrinted)
                if let found = reader.goChoices {
                    Text(found.message).foregroundStyle(.secondary)
                    ForEach(found.choices, id: \.page) { choice in
                        Button(choice.label) { reader.goTo(choice.page) }
                    }
                }
            }
            .padding(DesignTokens.gapSection)
            .frame(minWidth: 250)
        }
    }

    private var byline: String {
        [reader.document?.authors, reader.document?.year].compactMap { $0 }.joined(separator: " · ")
    }

    private func goToPage() {
        reader.printed = ""
        reader.showGo = true
    }

    private func position(_ count: Int) -> some View {
        let args = [("index", String(reader.current.page)), ("count", String(count))]
        let spoken = args.reduce(reader.words["reader-page-of"] ?? "") { text, pair in
            text.replacingOccurrences(of: "{" + pair.0 + "}", with: pair.1)
        }
        return Button(reader.word("find-count", args), action: goToPage)
            .monospacedDigit().foregroundStyle(.secondary)
            .accessibilityLabel(spoken).help(reader.word("go-to-page"))
    }

    private var zoomMenu: some View {
        Menu {
            Button(reader.word("fit-width")) { reader.zoom = .fitWidth }
            Button(reader.word("actual-size")) { reader.zoom = .actualSize }
            ForEach([50, 75, 100, 125, 150, 200, 300, 400], id: \.self) { percent in
                Button((Double(percent) / 100).formatted(.percent)) { reader.zoom = .scale(CGFloat(percent) / 100) }
            }
        } label: {
            Label(reader.word("zoom"), systemImage: "plus.magnifyingglass")
        }
    }

    private var sections: some View {
        Picker("", selection: $reader.sidebar) {
            ForEach(PreviewReader.Sidebar.allCases, id: \.self) { section in
                if reader.offers(section) {
                    Text(reader.word(section.rawValue)).tag(section)
                }
            }
        }
        .labelsHidden()
        .accessibilityLabel(reader.word("sidebar"))
    }

    @ViewBuilder private var sidebar: some View {
        if let document = reader.document {
            VStack(spacing: 0) {
                ViewThatFits(in: .horizontal) {
                    sections.pickerStyle(.segmented).fixedSize()
                    sections.pickerStyle(.menu)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, DesignTokens.gapSection).padding(.vertical, DesignTokens.gapGroup)
                ScrollViewReader { sidebar in
                    List(selection: sidebarSelection) {
                        switch reader.sidebar {
                        case .contents:
                            ForEach(Array(reader.outline.enumerated()), id: \.offset) { index, entry in
                                Text(entry.title)
                                    .fixedSize(horizontal: false, vertical: true)
                                    .listRowInsets(EdgeInsets(top: DesignTokens.gapTight, leading: DesignTokens.gapSection,
                                                              bottom: DesignTokens.gapTight, trailing: DesignTokens.gapGroup))
                                    .padding(.leading, CGFloat((Int(entry.level) - 1).clamped(to: 0...7)) * 9)
                                    .tag(index)
                            }
                        case .pages:
                            ForEach(1...max(1, document.pages), id: \.self) { number in
                                PreviewThumbnail(reader: reader, document: document.doc, number: number)
                                    .tag(number)
                            }
                        case .highlights:
                            ForEach(Array(reader.savedMarks.enumerated()), id: \.offset) { index, mark in
                                PreviewHighlightRow(mark: mark).tag(index).selectionDisabled(mark.place == nil)
                            }
                        case .matches:
                            ForEach(Array(reader.matches.enumerated()), id: \.offset) { index, hit in
                                Text(hit.snippet).fixedSize(horizontal: false, vertical: true).tag(index)
                            }
                        }
                    }
                    .listStyle(.plain)
                    .scrollContentBackground(.hidden)
                    .font(.body)
                    .foregroundStyle(Color(nsColor: .labelColor))
                    .environment(\.defaultMinListRowHeight, 32)
                    .onChange(of: sidebarSelection.wrappedValue, initial: true) { _, row in
                        if let row { sidebar.scrollTo(row) }
                    }
                    .onChange(of: reader.sidebar) { _, _ in
                        if let row = sidebarSelection.wrappedValue {
                            DispatchQueue.main.async { sidebar.scrollTo(row) }
                        }
                    }
                }
                if reader.sidebar == .contents, reader.outlineInferred, !reader.outline.isEmpty {
                    Text(reader.word("inferred")).font(.footnote).foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(DesignTokens.gapSection)
                }
            }
        }
    }

    private var sidebarSelection: Binding<Int?> {
        Binding(get: {
            switch reader.sidebar {
            case .contents:
                reader.outline.lastIndex {
                    let start = PreviewPlace($0.place)
                    return (start.page, start.y) <= (reader.current.page, reader.current.y)
                }
            case .pages:
                reader.current.page
            case .highlights:
                reader.savedMarks.lastIndex { $0.place.map(PreviewPlace.init) == reader.current }
            case .matches:
                reader.currentMatch
            }
        }, set: { row in
            guard let row else { return }
            switch reader.sidebar {
            case .contents:
                guard reader.outline.indices.contains(row) else { return }
                reader.move(to: PreviewPlace(reader.outline[row].place))
            case .pages:
                reader.move(to: PreviewPlace(page: row))
            case .highlights:
                guard reader.savedMarks.indices.contains(row), let place = reader.savedMarks[row].place else { return }
                reader.move(to: PreviewPlace(place))
            case .matches:
                reader.chooseMatch(row)
            }
        })
    }

    @ViewBuilder private var detail: some View {
        if let document = reader.document {
            PreviewCanvas(pageCount: document.pages, initialPage: document.first?.canvas, jump: reader.jump,
                zoom: reader.zoom, highlights: reader.marks, selection: reader.selectionMarks,
                pageLabels: reader.pageInfo.mapValues(\.indicator),
                title: reader.title, drawFailure: reader.word("error-page"),
                noText: reader.word("no-text"), selectLabel: SettingsDeclaration.text("settings-detail-select"),
                loadPage: { try await reader.page($0, in: document.doc) },
                loadTile: { try await reader.client.tile($0, in: document.doc) },
                loadText: { try await reader.client.text($0, in: document.doc) },
                onPlace: reader.remember, onSelectionStart: reader.beginSelection, onSelection: reader.setSelection,
                onFit: { reader.fittedScale = $0 }, onZoom: { reader.zoom = $0 }, onStep: reader.changeZoom,
                register: { view in
                    reader.pagesView = view
                    DispatchQueue.main.async {
                        guard !reader.showFind, !reader.showGo, reader.pagesWanted == 0 else { return }
                        view.window?.makeFirstResponder(view)
                    }
                }, menu: reader.menu)
                .id(document.doc)
        } else if reader.error != nil {
            PreviewOpenFailureView(reader: reader, compact: false)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    private var findBar: some View {
        HStack {
            NativeTextField(text: reader.query, focusOnAttach: true, placeholder: reader.word("find-hint"),
                            label: reader.word("find-hint"), register: { reader.findField = $0 },
                            change: {
                                reader.query = $0
                                reader.find($0, moveToFirst: true)
                            })
            if reader.searching { ProgressView().controlSize(.small) }
            if let scans = reader.screen?.scans { Button(scans, action: reader.readScans) }
            Text(reader.matchLabel).monospacedDigit()
            Button(reader.word("previous-match"), systemImage: "chevron.up") { reader.stepMatch(-1) }
                .labelStyle(.iconOnly).disabled(reader.screen?.hasHits != true)
            Button(reader.word("next-match"), systemImage: "chevron.down") { reader.stepMatch(1) }
                .labelStyle(.iconOnly).disabled(reader.screen?.hasHits != true)
            Button(PickerWords.text(.readerCloseFind), systemImage: "xmark") { reader.closeFind() }
                .labelStyle(.iconOnly)
        }
        .padding(DesignTokens.gapRelated)
    }

    @ScaledMetric private var citationSize: CGFloat = 15
    @State private var expanded = false

    private var footer: some View {
        let quote = reader.word("copy-with-citation")
        return CitationLayout(readableWidth: citationSize * 15) {
            citation
            Text(quote).hidden().accessibilityHidden(true)
                .padding(.horizontal, DesignTokens.gapRelated)
                .overlay(alignment: .leading) {
                    if reader.screen?.quote == true {
                        Button(quote) { reader.act(.copyWithCitation) }
                            .buttonStyle(.borderless)
                    } else if let through = reader.screen?.through {
                        Button(through) { reader.act(.citeThrough) }
                            .buttonStyle(.link).help(through).accessibilityHint(reader.word("since-cited"))
                    }
                }
                .lineLimit(1)
            PreviewCitePages(reader: reader)
        }
        .padding(.horizontal, DesignTokens.gapSection)
        .background(.regularMaterial)
        .overlay(alignment: .top) { Divider() }
    }

    private var citation: some View {
        let text = reader.document?.linkLabel == nil ? reader.correction ?? reader.citation ?? "" : reader.word("unlinked")
        let notice = reader.searchFailure ?? (reader.status == reader.correction ? nil : reader.status)
        return HStack(spacing: DesignTokens.gapRelated) {
            if reader.formatting { ProgressView().controlSize(.small) }
            Button { expanded = true } label: {
                Text(text.isEmpty ? " " : text).font(.system(size: citationSize)).lineLimit(1).truncationMode(.middle)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(text)
            .popover(isPresented: $expanded) {
                ScrollView {
                    Text([text, notice].compactMap { $0 }.joined(separator: "\n\n"))
                        .textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
                }
                    .frame(width: 360, height: 140).padding()
            }
            if let notice {
                Button { expanded = true } label: {
                    Text(notice).font(.callout).foregroundStyle(.secondary).lineLimit(1)
                }
                .buttonStyle(.plain).help(notice)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// Reserve the quotation button even before selection. On the smallest
/// sheets it shares the citation row, leaving Page and Cite together.
private struct CitationLayout: Layout {
    let readableWidth: CGFloat

    private func rows(_ width: CGFloat, _ views: Subviews) -> (size: CGSize, frames: [CGRect]) {
        let secondary = views[1].sizeThatFits(.unspecified)
        let controls = views[2].sizeThatFits(.unspecified)
        let both = secondary.width + 8 + controls.width
        let single = width >= readableWidth + 8 + both
        let split = width < both
        let available = max(0, width - (single ? both + 8 : split ? secondary.width + 8 : 0))
        let text = views[0].sizeThatFits(.init(width: available, height: nil))
        let top = max(text.height, split ? secondary.height : 0)
        let bottom = max(controls.height, split ? 0 : secondary.height)
        let height = single ? max(52, max(top, bottom) + 12) : max(68, top + bottom + 12)
        let first = single ? height / 2 : (height - bottom - 4) / 2
        let last = single ? first : (height + top + 4) / 2
        return (CGSize(width: width, height: height), [
            CGRect(x: 0, y: first - text.height / 2, width: available, height: text.height),
            CGRect(x: split ? width - secondary.width : single ? width - both : 0,
                   y: (split ? first : last) - secondary.height / 2, width: secondary.width, height: secondary.height),
            CGRect(x: max(0, width - controls.width), y: last - controls.height / 2,
                   width: min(width, controls.width), height: controls.height)
        ])
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        rows(proposal.replacingUnspecifiedDimensions().width, subviews).size
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for (view, frame) in zip(subviews, rows(bounds.width, subviews).frames) {
            view.place(at: CGPoint(x: bounds.minX + frame.minX, y: bounds.minY + frame.minY),
                       proposal: ProposedViewSize(frame.size))
        }
    }
}

private struct PreviewCitePages: View {
    @ObservedObject var reader: PreviewReader
    @FocusState private var focused: Bool

    var body: some View {
        HStack(spacing: DesignTokens.gapRelated) {
            Text(PickerWords.text(.readerPage)).foregroundStyle(.secondary)
            TextField(PickerWords.text(.readerPrintedPage), text: $reader.pages)
                .textFieldStyle(.roundedBorder)
                .monospacedDigit()
                .frame(minWidth: 76, idealWidth: 90, maxWidth: 110)
                .focused($focused)
                .disabled(!reader.canCite)
                .onSubmit { reader.submitPages() }
                .onChange(of: focused) { reader.editingPages = focused }
                .onDisappear { reader.editingPages = false }
            Button(action: reader.cite) {
                let label = reader.document?.linkLabel == nil ? reader.citeLabel ?? reader.word("cite") : reader.word("cite")
                Text(label).hidden().overlay { Text(reader.copied ? reader.word("copied") : label) }
                    .frame(minHeight: 32)
            }
            .buttonStyle(.borderedProminent).controlSize(.large)
            .disabled(!reader.canSubmit)
            .layoutPriority(1)
        }
        .lineLimit(1)
        .onChange(of: reader.pagesWanted, initial: true) { if reader.pagesWanted > 0 { focused = true } }
    }
}

/// One highlight in the sidebar: its color, its words, then its page and note.
private struct PreviewHighlightRow: View {
    let mark: PreviewWireHighlight

    var body: some View {
        HStack(alignment: .top, spacing: DesignTokens.gapRelated) {
            Capsule()
                .fill(Color(nsColor: PreviewCanvasMark.color(mark.color) ?? .systemYellow))
                .frame(width: 4)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                Text(mark.title)
                if let detail = mark.detail {
                    Text(detail).font(.subheadline).foregroundStyle(supportingInk)
                }
            }
            .fixedSize(horizontal: false, vertical: true)
        }
        .padding(.vertical, DesignTokens.gapTight)
        .accessibilityElement(children: .combine)
    }
}

private struct PreviewThumbnail: View {
    @ObservedObject var reader: PreviewReader
    let document: PreviewDocumentHandle
    let number: Int
    @Environment(\.displayScale) private var displayScale
    @State private var image: CGImage?

    private var label: String {
        reader.pageInfo[number]?.label ?? reader.word("pdf-page", [("page", String(number))])
    }

    var body: some View {
        VStack(spacing: DesignTokens.gapTight) {
            ZStack {
                if let image {
                    Image(decorative: image, scale: displayScale)
                        .resizable()
                        .scaledToFit()
                } else {
                    RoundedRectangle(cornerRadius: DesignTokens.radiusSmall).fill(.white)
                        .frame(width: 56, height: 74)
                }
            }
            .frame(width: 78, height: 78)
            .accessibilityHidden(true)
            Text(label).monospacedDigit().lineLimit(1)
        }
        .frame(maxWidth: .infinity)
        .padding(DesignTokens.gapTight)
        .task(id: document) {
            image = try? await reader.thumbnail(number, in: document, backingScale: displayScale)
        }
    }
}

private extension Int {
    func clamped(to range: ClosedRange<Int>) -> Int {
        Swift.min(range.upperBound, Swift.max(range.lowerBound, self))
    }
}


struct PreviewOpenFailureView: View {
    @ObservedObject var reader: PreviewReader
    let compact: Bool

    var body: some View {
        if let error = reader.error {
            VStack(spacing: DesignTokens.gapGroup) {
                Text(error)
                    .multilineTextAlignment(.center)
                if reader.canRetry { Button(reader.word("try-again")) { reader.open(compact: compact) } }
                if let recovery = reader.openFailure?.recovery, let url = URL(string: recovery.uri) {
                    Button(recovery.label) { NSWorkspace.shared.open(url) }
                }
            }
            .padding()
        }
    }
}
