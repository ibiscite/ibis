import AppKit
import PDFKit
import SwiftUI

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
    @Published private(set) var selection: String?
    @Published private(set) var quoting = false
    @Published private(set) var problem: String?
    @Published private(set) var findOpen = false
    @Published private(set) var findQuery = ""
    @Published private(set) var matchIndex: Int?
    @Published private(set) var matches: [PDFSelection] = []
    @Published var history: [String] = []
    weak var findField: NSTextField?
    private var pendingFind: Task<Void, Never>?

    init?(row: PickerRow, source: PickerPeekPdf, store: PickerStore) {
        guard let url = URL(string: source.uri), url.isFileURL,
              let document = PDFDocument(url: url), !document.isLocked, document.pageCount > 0 else { return nil }
        self.row = row
        self.source = source
        self.store = store
        self.document = document
        quoteEngine = store.libraryReader()
        if let label = store.details(for: row.id).locator, label.term == .page,
           source.pageLabels?.count == document.pageCount, let index = source.pageLabels?.firstIndex(of: label.value) {
            pageIndex = index
        }
        locator = verifiedLabel(for: pageIndex) ?? ""
    }

    var printedPage: String? {
        let label = locator.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !label.isEmpty, label.count <= 64, !label.unicodeScalars.contains(where: CharacterSet.controlCharacters.contains)
        else { return nil }
        return label
    }

    var canQuote: Bool {
        source.attachment != nil && selection != nil && printedPage != nil && !quoting
    }

    func updateSource(_ value: PickerPeekPdf) {
        guard value != source else { return }
        cancelQuote()
        source = value
        if locator.isEmpty { locator = verifiedLabel(for: pageIndex) ?? "" }
    }

    private func verifiedLabel(for index: Int) -> String? {
        guard let labels = source.pageLabels, labels.count == document.pageCount, labels.indices.contains(index) else { return nil }
        return labels[index]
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
    }

    func syncPage(in view: PDFView, choosing: Bool) {
        guard pageView === view, pageViewReady, let page = view.currentPage else { return }
        let index = document.index(for: page)
        guard (0..<document.pageCount).contains(index), index != pageIndex else { return }
        cancelQuote()
        pageIndex = index
        locator = enteredLabels[index] ?? verifiedLabel(for: index) ?? ""
        selection = nil
        problem = nil
        if choosing { updateCitation() }
    }

    func step(_ delta: Int) {
        let target = pageIndex + delta
        guard pageViewReady, (0..<document.pageCount).contains(target),
              let pageView, let page = document.page(at: target) else { return }
        pageView.go(to: page)
        syncPage(in: pageView, choosing: true)
    }

    func setLocator(_ value: String) {
        cancelQuote()
        locator = value
        enteredLabels[pageIndex] = value
        problem = nil
        updateCitation()
    }

    func openFind() {
        if findOpen { findField?.focus() }
        else { findOpen = true }
    }

    func closeFind() {
        findOpen = false
        searchPDF("")
    }

    func searchPDF(_ query: String) {
        pendingFind?.cancel()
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
        guard findOpen, !findQuery.isEmpty, matches.count < 200,
              match.string?.localizedCaseInsensitiveContains(findQuery) == true else { return }
        matches.append(match)
    }

    func finishFind() {
        guard findOpen, !matches.isEmpty, matchIndex == nil else { return }
        stepMatch(1)
    }

    func stepMatch(_ delta: Int) {
        guard !matches.isEmpty, let pageView else { return }
        let index = ((matchIndex ?? (delta > 0 ? -1 : 0)) + delta + matches.count) % matches.count
        let match = matches[index]
        matchIndex = index
        match.color = .systemYellow.withAlphaComponent(0.45)
        pageView.highlightedSelections = [match]
        pageView.go(to: match)
        syncPage(in: pageView, choosing: true)
    }

    private func updateCitation() {
        store?.usePeekPage(row.id, printedPage: printedPage)
    }

    func selectedText(_ value: PDFSelection?) {
        let words = value?.string?.trimmingCharacters(in: .whitespacesAndNewlines)
        if value?.pages.count == 1, let page = value?.pages.first, document.index(for: page) == pageIndex,
           let words, !words.isEmpty, words.count <= 1024 {
            selection = words
        } else {
            selection = nil
        }
    }

    func cite() {
        guard let printedPage else { return }
        store?.usePeekPage(row.id, printedPage: printedPage, deliverNow: true)
    }

    func quickLook() {
        guard store?.panel?.showQuickLook([source.uri]) == true else { store?.reportFailedAction(); return }
    }

    func quote() {
        guard canQuote, let attachment = source.attachment, let selection, let printedPage else { return }
        let index = pageIndex
        let style = source.quoteStyle
        quoting = true
        problem = nil
        quoteTask = Task { [weak self] in
            guard let self else { return }
            defer { if !Task.isCancelled { quoting = false } }
            do {
                let result = try await quoteEngine.quote(attachment: attachment, text: selection, pdfPage: UInt32(index + 1),
                                                         page: printedPage, citeFingerprint: row.cite, style: style)
                guard !Task.isCancelled, store?.peek == row.id, index == pageIndex, selection == self.selection,
                      printedPage == self.printedPage else { return }
                if let text = result.text {
                    if store?.copyText(text, receipt: PickerWords.text(.readerQuoteCopied)) != true {
                        problem = PickerWords.text(.readerQuoteFailed)
                    }
                    return
                }
                problem = result.notice
            } catch {
                if !Task.isCancelled, index == pageIndex { problem = pickerError(error) }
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
                    Button(PickerWords.text(.readerQuickLook), action: reader.quickLook).buttonStyle(.borderless)
                }
            }
            PeekPDFPages(reader: reader, scale: scale)
                .frame(height: max(120, min(width, height - 144)))
                .clipShape(.rect(cornerRadius: scale.rowCorner))
            HStack(spacing: scale.spacing) {
                Text(PickerWords.text(.readerPage)).macTextStyle(.subheadline).accessibilityHidden(true)
                TextField(PickerWords.text(.readerPrintedPage), text: Binding(get: { reader.locator }, set: reader.setLocator),
                          prompt: Text(PickerWords.text(.readerPrinted)))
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
            pdf.autoScales = true
            pdf.displayMode = .singlePage
            pdf.backgroundColor = .controlBackgroundColor
            pdf.setAccessibilityLabel(PickerWords.text(.readerPages))
            pdf.document = reader.document
            reader.attach(pdf)
            let thumbnails = PDFThumbnailView()
            thumbnails.pdfView = pdf
            thumbnails.backgroundColor = .controlBackgroundColor
            thumbnails.labelFont = .systemFont(ofSize: NSFont.smallSystemFontSize, weight: .semibold)
            thumbnails.maximumNumberOfColumns = 1
            thumbnails.thumbnailSize = NSSize(width: scale.iconWidth * 3, height: scale.iconWidth * 4)
            thumbnails.allowsDragging = false
            thumbnails.setAccessibilityLabel(PickerWords.text(.readerPageThumbnails))
            let column = NSStackView(views: [thumbnails, pdf])
            column.orientation = .horizontal
            column.alignment = .top
            column.spacing = 1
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

        override func layout() {
            super.layout()
            useOverlayScrollers(in: self)
        }

        private func useOverlayScrollers(in view: NSView) {
            if let scroll = view as? NSScrollView {
                if scroll.scrollerStyle != .overlay { scroll.scrollerStyle = .overlay }
                if !scroll.autohidesScrollers { scroll.autohidesScrollers = true }
            }
            for child in view.subviews { useOverlayScrollers(in: child) }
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
                if let view { self?.reader.syncPage(in: view, choosing: view.window?.isKeyWindow == true) }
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
