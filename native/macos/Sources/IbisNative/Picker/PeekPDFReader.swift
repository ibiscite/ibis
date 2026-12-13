import AppKit
import PDFKit
import SwiftUI

/// Selected words and the PDF page they start on, which may run on to the next.
struct PeekPDFSelection: Equatable {
    let words: String
    let page: Int
    let runsOn: Bool
}

/// What a quotation asks the engine: the selection and the printed pages it is cited by.
struct PeekPDFQuote: Equatable {
    let selection: PeekPDFSelection
    let printed: String
    /// The next page's printed number; nil cites the first page alone.
    let nextPrinted: String?
}

/// One private, engine-resolved attachment and its current citable page.
@MainActor
final class PeekPDFReader: ObservableObject {
    let row: PickerRow
    let document: PDFDocument
    private(set) weak var pageView: PDFView?
    private(set) var pageViewReady = false
    private(set) var source: PickerPeekPdf
    private weak var store: PickerStore?
    private let quoteEngine: LibraryEngine
    private var enteredLabels: [Int: String] = [:]
    private var quoteTask: Task<Void, Never>?
    @Published private(set) var pageIndex = 0
    @Published private(set) var locator = ""
    @Published private(set) var selection: PeekPDFSelection?
    @Published private(set) var quoting = false
    @Published private(set) var problem: String?
    @Published private(set) var findOpen = false
    @Published private(set) var findQuery = ""
    @Published private(set) var matchIndex: Int?
    @Published private(set) var matches: [PDFSelection] = []
    @Published var history: [String] = []
    weak var findField: NSTextField?
    private var pendingFind: Task<Void, Never>?
    /// The printed page minus the PDF page, as the engine learned it. Never with verified labels.
    private var offset: Int?
    /// A number the person typed that the engine has yet to hear.
    private var typedPrinted: PickerPrintedPage?
    private var placeTask: Task<Void, Never>?
    private var placeUnsaved = false
    private var choosingPages = false
    /// The search's words, looked for once the first page shows.
    private(set) var openingQuery: String
    private let openedAt: Int
    /// Looking for the search's words after opening; the reader stays where it opened meanwhile.
    private(set) var openingFind = false
    private var openingDeadline: Task<Void, Never>?
    /// Scrolling past pages names each one in the citation once the pages come to rest.
    private var citationTask: Task<Void, Never>?

    /// Opens on the page the citation names, else on the page last read here,
    /// else on page 1 until the search's first match after page 1 is found.
    init?(row: PickerRow, source: PickerPeekPdf, store: PickerStore) {
        guard let url = URL(string: source.uri), url.isFileURL,
              let document = PDFDocument(url: url), !document.isLocked, document.pageCount > 0 else { return nil }
        self.row = row
        self.source = source
        self.store = store
        self.document = document
        quoteEngine = store.libraryReader()
        let offset = source.place?.offset.map(Int.init)
        var cited: Int?
        if let label = store.details(for: row.id).locator, label.term == .page {
            if source.pageLabels?.count == document.pageCount {
                cited = source.pageLabels?.firstIndex(of: label.value)
            } else if let offset, let printed = Int(label.value), (0..<document.pageCount).contains(printed - offset - 1) {
                cited = printed - offset - 1
            }
        }
        var opening = 0
        var placed = true
        if let cited {
            opening = cited
        } else if let page = source.place?.page.map(Int.init), (1...document.pageCount).contains(page) {
            opening = page - 1
        } else {
            placed = false
        }
        let query = store.query.trimmingCharacters(in: .whitespacesAndNewlines)
        openingQuery = !placed && query.count >= 3 ? query : ""
        openedAt = opening
        self.offset = offset
        pageIndex = opening
        locator = label(for: opening)
    }

    var printedPage: String? { Self.citable(locator) }

    private static func citable(_ label: String) -> String? {
        let label = label.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !label.isEmpty, label.count <= 64, !label.unicodeScalars.contains(where: CharacterSet.controlCharacters.contains)
        else { return nil }
        return label
    }

    /// The selection with its pages' printed numbers. The first page needs one; the
    /// next page's, when the words run on to it, makes the citation a page range.
    var quotation: PeekPDFQuote? {
        guard source.attachment != nil, let selection, let printed = Self.citable(label(for: selection.page)) else { return nil }
        let next = selection.runsOn ? Self.citable(label(for: selection.page + 1)) : nil
        return PeekPDFQuote(selection: selection, printed: printed, nextPrinted: next)
    }

    var canQuote: Bool { quotation != nil && !quoting }

    var inZotero: Bool { source.zoteroAttachment != nil }

    /// Each revision renders Peek again. Only another file, labels or style end a
    /// quotation; the remembered place applies once, when the reader opens.
    func updateSource(_ value: PickerPeekPdf) {
        guard value != source else { return }
        if value.uri != source.uri || value.attachment != source.attachment
            || value.pageLabels != source.pageLabels || value.quoteStyle != source.quoteStyle {
            cancelQuote()
        }
        source = value
        if locator.isEmpty { locator = label(for: pageIndex) }
    }

    private func verifiedLabel(for index: Int) -> String? {
        guard let labels = source.pageLabels, labels.count == document.pageCount, labels.indices.contains(index) else { return nil }
        return labels[index]
    }

    /// What the person typed on this page, else its verified label, else the learned offset's number.
    private func label(for index: Int) -> String {
        if let typed = enteredLabels[index] { return typed }
        if let label = verifiedLabel(for: index) { return label }
        guard source.pageLabels == nil, let offset, index + 1 + offset >= 1 else { return "" }
        return String(index + 1 + offset)
    }

    func attach(_ view: PDFView) {
        pageView = view
        pageViewReady = false
    }

    func startReading(_ view: PDFView) {
        guard pageView === view, !pageViewReady, view.window != nil else { return }
        view.layoutSubtreeIfNeeded()
        if let page = document.page(at: pageIndex) { view.go(to: page) }
        pageViewReady = true
        syncPage(in: view, choosing: false)
        findOpeningMatch()
    }

    /// PDFKit's current page: where going to a page put the pages, or the page scrolled to.
    /// `settled` names it in the citation now; scrolling names it once the pages rest.
    func syncPage(in view: PDFView, choosing: Bool, remembering: Bool = true, settled: Bool = true) {
        guard pageView === view, pageViewReady, let page = view.currentPage else { return }
        let index = document.index(for: page)
        guard (0..<document.pageCount).contains(index), index != pageIndex else { return }
        pageIndex = index
        locator = label(for: index)
        problem = nil
        choosingPages = choosing
        citationTask?.cancel()
        citationTask = nil
        if choosing, settled {
            updateCitation()
        } else if choosing {
            citationTask = Task { [weak self] in
                try? await Task.sleep(for: .milliseconds(250))
                guard !Task.isCancelled, let self, choosingPages else { return }
                updateCitation()
            }
        }
        // A number typed on the page just left numbers this one.
        if remembering { savePlace(now: typedPrinted != nil) }
    }

    /// Open at Page can arrive before PDFKit attaches or after the person has
    /// scrolled. Navigating to the citation must not edit it.
    func openPage(_ number: UInt64) -> Bool {
        openingQuery = ""
        closeFind()
        citationTask?.cancel()
        choosingPages = false
        guard number > 0, number <= document.pageCount, let page = document.page(at: Int(number) - 1) else { return false }
        if pageViewReady, let pageView {
            pageView.go(to: page)
            syncPage(in: pageView, choosing: false)
        } else {
            pageIndex = Int(number) - 1
            locator = label(for: pageIndex)
        }
        return true
    }

    func step(_ delta: Int) {
        let target = pageIndex + delta
        guard pageViewReady, (0..<document.pageCount).contains(target),
              let pageView, let page = document.page(at: target) else { return }
        pageView.go(to: page)
        syncPage(in: pageView, choosing: true)
    }

    enum Zoom { case larger, smaller, actualSize, fitWidth }

    /// Zooms as Preview does. PDFKit keeps the current page, so the citation keeps it too.
    func zoom(_ zoom: Zoom) {
        guard pageViewReady, let pageView else { return }
        switch zoom {
        case .larger: if pageView.canZoomIn { pageView.zoomIn(nil) }
        case .smaller: if pageView.canZoomOut { pageView.zoomOut(nil) }
        case .actualSize:
            pageView.autoScales = false
            pageView.scaleFactor = 1
        case .fitWidth: pageView.autoScales = true
        }
    }

    /// Opens this PDF in Zotero's reader at the page in view.
    func openInZotero() {
        guard let key = source.zoteroAttachment else { return }
        let page = UInt32(pageIndex + 1)
        Task { [weak self, quoteEngine, row] in
            let uri = try? await quoteEngine.zoteroLink(item: row.id, attachment: key, pdfPage: page)
            if let uri, let url = URL(string: uri), NSWorkspace.shared.open(url) { return }
            self?.store?.reportFailedAction()
        }
    }

    func setLocator(_ value: String) {
        cancelQuote()
        locator = value
        enteredLabels[pageIndex] = value
        problem = nil
        updateCitation()
        typedPrinted = PickerPrintedPage(label: value, page: UInt64(pageIndex + 1))
        savePlace(now: false)
    }

    /// The engine keeps the page read and learns from a typed number. Typing and
    /// paging wait a moment, so a keystroke or a page flip is not a write.
    private func savePlace(now: Bool) {
        guard source.place != nil else { return }
        placeTask?.cancel()
        placeUnsaved = true
        if now { flushPlace(); return }
        placeTask = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(400))
            guard !Task.isCancelled else { return }
            self?.flushPlace()
        }
    }

    func flushPlace() {
        placeTask?.cancel()
        placeTask = nil
        guard placeUnsaved, let key = source.place?.key, let store else { return }
        placeUnsaved = false
        let request = PickerPdfPlaceRequest(key: key, page: UInt64(pageIndex + 1), printed: typedPrinted)
        typedPrinted = nil
        Task { [weak self, store] in
            guard let place = await store.rememberPdfPlace(request) else { return }
            self?.learned(place)
        }
    }

    /// A new offset numbers the page on screen unless the person typed one there.
    private func learned(_ place: PickerPdfPlace) {
        guard place.key == source.place?.key else { return }
        let learned = place.offset.map(Int.init)
        guard learned != offset else { return }
        // Other pages' numbers change too, and with them what a selection can cite.
        objectWillChange.send()
        offset = learned
        let label = label(for: pageIndex)
        guard enteredLabels[pageIndex] == nil, label != locator else { return }
        cancelQuote()
        locator = label
        if choosingPages { updateCitation() }
    }

    /// The panel lets this reader go: stop its work and keep its place.
    func close() {
        cancelQuote()
        closeFind()
        citationTask?.cancel()
        citationTask = nil
        flushPlace()
    }

    func openFind() {
        if findOpen { findField?.focus(); return }
        findOpen = true
        // The opening match came from the picker's search; Find starts empty.
        searchPDF("")
    }

    func closeFind() {
        findOpen = false
        searchPDF("")
    }

    /// Looks for the search's words with PDFKit's background Find once the first
    /// page shows, and goes to the first match after page 1 unless the person has
    /// turned the page. Gives up after two seconds, so a long PDF costs no more.
    private func findOpeningMatch() {
        guard !openingQuery.isEmpty, !findOpen, !openingFind, matches.isEmpty else { return }
        openingFind = true
        findQuery = openingQuery
        document.beginFindString(openingQuery, withOptions: .caseInsensitive)
        openingDeadline = Task { [weak self] in
            try? await Task.sleep(for: .seconds(2))
            guard !Task.isCancelled, let self, openingFind else { return }
            stopOpeningFind()
            if matches.isEmpty { findQuery = "" }
        }
    }

    private func stopOpeningFind() {
        openingDeadline?.cancel()
        openingDeadline = nil
        guard openingFind else { return }
        openingFind = false
        document.cancelFindString()
    }

    func searchPDF(_ query: String) {
        pendingFind?.cancel()
        stopOpeningFind()
        document.cancelFindString()
        findQuery = query
        matches = []
        matchIndex = nil
        pageView?.highlightedSelections = nil
        guard findOpen, !query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
        pendingFind = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(130))
            guard !Task.isCancelled, let self, findOpen, findQuery == query else { return }
            document.beginFindString(query, withOptions: .caseInsensitive)
        }
    }

    func found(_ match: PDFSelection) {
        guard findOpen || openingFind, !findQuery.isEmpty, matches.count < 200,
              match.string?.localizedCaseInsensitiveContains(findQuery) == true else { return }
        guard openingFind else { matches.append(match); return }
        // Title words land on the first page; only a later match is worth opening on.
        guard let page = match.pages.first, document.index(for: page) > 0 else { return }
        matches.append(match)
        stopOpeningFind()
        guard let pageView, pageIndex == openedAt else { return }
        show(match, at: 0, in: pageView, choosing: false)
    }

    func finishFind() {
        if openingFind {
            stopOpeningFind()
            if matches.isEmpty { findQuery = "" }
            return
        }
        guard findOpen, !matches.isEmpty, matchIndex == nil else { return }
        stepMatch(1)
    }

    func stepMatch(_ delta: Int) {
        guard !matches.isEmpty, let pageView else { return }
        let index = ((matchIndex ?? (delta > 0 ? -1 : 0)) + delta + matches.count) % matches.count
        show(matches[index], at: index, in: pageView, choosing: true)
    }

    private func show(_ match: PDFSelection, at index: Int, in pageView: PDFView, choosing: Bool) {
        matchIndex = index
        match.color = .systemYellow.withAlphaComponent(0.45)
        pageView.highlightedSelections = [match]
        pageView.go(to: match)
        // The opening match is not where the person read, so it keeps the remembered page.
        syncPage(in: pageView, choosing: choosing, remembering: choosing)
    }

    private func updateCitation() {
        store?.usePeekPage(row.id, printedPage: printedPage)
    }

    /// Words on one page, or running from one page on to the next.
    func selectedText(_ value: PDFSelection?) {
        let words = value?.string?.trimmingCharacters(in: .whitespacesAndNewlines)
        let pages = Set((value?.pages ?? []).map(document.index(for:))).sorted()
        if let words, !words.isEmpty, words.count <= 1024, let first = pages.first,
           pages.count == 1 || pages == [first, first + 1] {
            selection = PeekPDFSelection(words: words, page: first, runsOn: pages.count == 2)
        } else {
            selection = nil
        }
    }

    func cite() {
        guard let printedPage else { return }
        citationTask?.cancel()
        citationTask = nil
        store?.usePeekPage(row.id, printedPage: printedPage, deliverNow: true)
    }

    func quickLook() {
        guard store?.panel?.showQuickLook([source.uri]) == true else { store?.reportFailedAction(); return }
    }

    /// The engine finds the words in its own text of the PDF and cites them in the reader's style.
    func quoted(_ ask: PeekPDFQuote) async throws -> LibraryQuote {
        guard let attachment = source.attachment else { throw LibraryEvidenceError.changed }
        let first = UInt32(ask.selection.page + 1)
        return try await quoteEngine.quote(attachment: attachment, text: ask.selection.words, pdfPage: first,
                                           page: ask.printed, citeFingerprint: row.cite, style: source.quoteStyle,
                                           nextPage: ask.selection.runsOn ? (first + 1, ask.nextPrinted) : nil)
    }

    func quote() {
        guard !quoting, let ask = quotation else { return }
        quoting = true
        problem = nil
        quoteTask = Task { [weak self] in
            guard let self else { return }
            defer { if !Task.isCancelled { quoting = false } }
            do {
                let result = try await quoted(ask)
                guard !Task.isCancelled, store?.peek == row.id, quotation == ask else { return }
                if let text = result.text {
                    if store?.copyText(text, receipt: PickerWords.text(.readerQuoteCopied)) != true {
                        problem = PickerWords.text(.readerQuoteFailed)
                    }
                    return
                }
                problem = result.notice
            } catch {
                if !Task.isCancelled, quotation == ask { problem = pickerError(error) }
            }
        }
    }

    func cancelQuote() {
        quoteTask?.cancel()
        quoteTask = nil
        quoting = false
    }
}

struct PeekPDFReaderView: View {
    @ObservedObject var reader: PeekPDFReader
    let scale: PickerScale
    let width: CGFloat
    let height: CGFloat

    var body: some View {
        VStack(alignment: .leading, spacing: scale.spacing) {
            if reader.findOpen { findBar }
            else {
                HStack(spacing: scale.spacing) {
                    Text(reader.row.title).macTextStyle(.headline).lineLimit(2)
                    Spacer(minLength: 0)
                    Text(PickerWords.text(.readerPageOf, String(reader.pageIndex + 1), String(reader.document.pageCount)))
                        .macTextStyle(.caption).foregroundStyle(.secondary).fixedSize()
                    Button(action: reader.openFind) {
                        Label(PickerWords.text(.readerFind), systemImage: "magnifyingglass").labelStyle(.iconOnly)
                    }
                    .buttonStyle(.borderless).help(PickerWords.text(.readerFindTip))
                    if reader.inZotero {
                        Button(action: reader.openInZotero) {
                            Label(PickerWords.text(.readerOpenInZotero), systemImage: "arrow.up.forward.app")
                                .labelStyle(.iconOnly)
                        }
                        .buttonStyle(.borderless).help(PickerWords.text(.readerOpenInZoteroTip))
                    }
                    Button(PickerWords.text(.readerQuickLook), action: reader.quickLook).buttonStyle(.borderless)
                }
            }
            PeekPDFPages(reader: reader, scale: scale)
                .frame(height: max(120, min(width, height - 144)))
                .background(.fill.tertiary)
                .clipShape(scale.innerCardShape)
            HStack(spacing: scale.spacing) {
                Text(PickerWords.text(.readerPage)).macTextStyle(.subheadline).accessibilityHidden(true)
                TextField(PickerWords.text(.readerPrintedPage), text: Binding(get: { reader.locator }, set: reader.setLocator),
                          prompt: Text(PickerWords.text(.readerPrinted)))
                    .textFieldStyle(.plain)
                    .pickerFieldSurface(scale)
                    .frame(width: scale.inset * 3.5)
                    .help(PickerWords.text(.readerPrintedTip))
                Spacer(minLength: 0)
                Button(action: reader.quote) { Text(PickerWords.text(.readerQuote)).foregroundStyle(.primary) }
                    .buttonStyle(.plain)
                    .disabled(!reader.canQuote)
                    .help(PickerWords.text(reader.canQuote ? .readerQuoteTip : .readerQuoteNeeds))
                Button(PickerWords.text(.readerCite), action: reader.cite)
                    .buttonStyle(.borderedProminent)
                    .disabled(reader.printedPage == nil)
                    .help(PickerWords.text(.readerCiteTip))
                    .anchor(.systemButton, if: ReviewState.requested != nil && reader.printedPage != nil)
            }
            if let problem = reader.problem { Text(problem).macTextStyle(.caption) }
            if !reader.history.isEmpty { PeekReferenceHistory(places: reader.history) }
        }
        .controlSize(scale.cardControlSize)
        .padding(scale.inset)
        .frame(width: width)
        .environment(\.pickerScale, scale)
    }

    private var findBar: some View {
        HStack(spacing: scale.tightSpacing) {
            NativeTextField(text: reader.findQuery, focusOnAttach: true, placeholder: PickerWords.text(.readerFind), style: .search,
                            register: { reader.findField = $0 }, change: reader.searchPDF)
            if !reader.findQuery.isEmpty {
                Text(reader.matches.isEmpty ? PickerWords.text(.readerNoMatches)
                     : PickerWords.text(.readerMatch, String((reader.matchIndex ?? 0) + 1), String(reader.matches.count)))
                    .macTextStyle(.caption).foregroundStyle(.secondary).fixedSize()
                    // Clear of the search field's focus ring, which draws outside the field.
                    .padding(.leading, scale.tightSpacing)
            }
            Button { reader.stepMatch(-1) } label: { Label(PickerWords.text(.readerPreviousMatch), systemImage: "chevron.up").labelStyle(.iconOnly) }
                .disabled(reader.matches.isEmpty)
            Button { reader.stepMatch(1) } label: { Label(PickerWords.text(.readerNextMatch), systemImage: "chevron.down").labelStyle(.iconOnly) }
                .disabled(reader.matches.isEmpty)
            Button(action: reader.closeFind) {
                Label(PickerWords.text(.readerCloseFind), systemImage: "xmark").labelStyle(.iconOnly)
            }
            .help(PickerWords.text(.readerCloseFindTip))
        }
    }
}

private struct PeekPDFPages: NSViewRepresentable {
    let reader: PeekPDFReader
    let scale: PickerScale

    func makeNSView(context: Context) -> Pages {
        let pages = Pages(reader: reader, scale: scale)
        context.coordinator.observe(pages.pdf)
        return pages
    }

    func updateNSView(_ pages: Pages, context: Context) {}

    func makeCoordinator() -> Coordinator { Coordinator(reader) }

    final class Pages: NSView {
        let pdf = PDFView()
        private weak var reader: PeekPDFReader?

        init(reader: PeekPDFReader, scale: PickerScale) {
            self.reader = reader
            super.init(frame: .zero)
            // One column of pages that scrolls, at the width of the view until the person zooms.
            pdf.autoScales = true
            pdf.displayMode = .singlePageContinuous
            pdf.backgroundColor = .controlBackgroundColor
            pdf.setAccessibilityLabel(PickerWords.text(.readerPages))
            pdf.document = reader.document
            reader.attach(pdf)
            let thumbnails = PDFThumbnailView()
            thumbnails.pdfView = pdf
            thumbnails.backgroundColor = .clear
            thumbnails.labelFont = .systemFont(ofSize: NSFont.smallSystemFontSize, weight: .semibold)
            thumbnails.maximumNumberOfColumns = 1
            thumbnails.thumbnailSize = NSSize(width: scale.iconWidth * 3, height: scale.iconWidth * 4)
            thumbnails.allowsDragging = false
            thumbnails.setAccessibilityLabel(PickerWords.text(.readerPageThumbnails))
            let column = NSStackView(views: [thumbnails, pdf])
            column.orientation = .horizontal
            column.alignment = .top
            column.spacing = DesignTokens.gapTight
            column.translatesAutoresizingMaskIntoConstraints = false
            addSubview(column)
            NSLayoutConstraint.activate([
                column.leadingAnchor.constraint(equalTo: leadingAnchor), column.trailingAnchor.constraint(equalTo: trailingAnchor),
                column.topAnchor.constraint(equalTo: topAnchor), column.bottomAnchor.constraint(equalTo: bottomAnchor),
                thumbnails.widthAnchor.constraint(equalToConstant: scale.iconWidth * 4),
                thumbnails.heightAnchor.constraint(equalTo: column.heightAnchor),
                pdf.heightAnchor.constraint(equalTo: column.heightAnchor),
            ])
        }

        required init?(coder: NSCoder) { nil }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            guard window != nil else { return }
            DispatchQueue.main.async { [weak self] in
                guard let self else { return }
                layoutSubtreeIfNeeded()
                reader?.startReading(pdf)
            }
        }

    }

    @MainActor final class Coordinator: NSObject {
        private let reader: PeekPDFReader

        init(_ reader: PeekPDFReader) { self.reader = reader }

        func observe(_ view: PDFView) {
            NotificationCenter.default.addObserver(self, selector: #selector(pageChanged(_:)),
                                                   name: .PDFViewPageChanged, object: view)
            NotificationCenter.default.addObserver(self, selector: #selector(selectionChanged(_:)),
                                                   name: .PDFViewSelectionChanged, object: view)
            NotificationCenter.default.addObserver(self, selector: #selector(matchFound(_:)),
                                                   name: .PDFDocumentDidFindMatch, object: reader.document)
            NotificationCenter.default.addObserver(self, selector: #selector(findEnded(_:)),
                                                   name: .PDFDocumentDidEndFind, object: reader.document)
        }

        @objc private func pageChanged(_ note: Notification) {
            guard let view = note.object as? PDFView else { return }
            DispatchQueue.main.async { [weak self, weak view] in
                if let view { self?.reader.syncPage(in: view, choosing: view.window?.isKeyWindow == true, settled: false) }
            }
        }

        @objc private func selectionChanged(_ note: Notification) {
            guard let view = note.object as? PDFView else { return }
            DispatchQueue.main.async { [weak self, weak view] in self?.reader.selectedText(view?.currentSelection) }
        }

        @objc private func matchFound(_ note: Notification) {
            guard let match = note.userInfo?["PDFDocumentFoundSelection"] as? PDFSelection else { return }
            DispatchQueue.main.async { [weak self] in self?.reader.found(match) }
        }

        @objc private func findEnded(_ note: Notification) {
            DispatchQueue.main.async { [weak self] in self?.reader.finishFind() }
        }
    }
}
