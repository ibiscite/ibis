import AppKit
import Combine
import SwiftUI

/// A fixed-width reader inside the picker. Search remains the text responder.
@MainActor
final class PeekPane: NSView {
    private let host = NSHostingView<PeekView?>(rootView: nil)
    private(set) var engineReader: PreviewReader?
    private var engineReaderObservation: AnyCancellable?
    private var engineRequest: PickerPeekRequest?
    private var engineDelay: Task<Void, Never>?
    var hasReader: Bool { engineReader?.isReady == true }
    /// Whether one of the paper's own controls has the keyboard. Space then presses it.
    var hasKeyboard: Bool {
        keyboard.focus?.wrappedValue != nil || (window?.firstResponder as? NSView)?.isDescendant(of: self) == true
    }
    private let keyboard = PeekKeyboard()
    private(set) var reviewAnchors: [PickerStore.Anchor: CGRect] = [:]
    var previewChanged: (() -> Void)?
    var expandPreview: ((PreviewOpenRequest) -> Void)?

    /// Tab from the picker's last button goes to the paper's first. False when it has none yet.
    func takeKeyboard() -> Bool {
        guard hasReader, !isHidden, let focus = keyboard.focus, let reader = engineReader else { return false }
        guard reader.canCite || reader.document?.peekOpenLabel != nil else { return false }
        window?.makeFirstResponder(host)
        focus.wrappedValue = reader.document?.peekOpenLabel != nil ? .open : .cite
        return true
    }

    override init(frame: CGRect) {
        super.init(frame: frame)
        host.safeAreaRegions = []
        host.sizingOptions = []
        host.frame = bounds
        host.autoresizingMask = [.width, .height]
        addSubview(host)
        wantsLayer = true
        clipsToBounds = true
        isHidden = true
    }

    /// In a short window the paper lies over the references, so nothing may show through it.
    var covers = false {
        didSet { if covers != oldValue { needsDisplay = true } }
    }

    override var wantsUpdateLayer: Bool { true }

    override func updateLayer() {
        layer?.backgroundColor = covers ? NSColor.windowBackgroundColor.cgColor
            : NSColor.controlBackgroundColor.withAlphaComponent(0.32).cgColor
    }

    required init?(coder: NSCoder) { nil }

    func openReader(asksPage: Bool = false) {
        guard let reader = engineReader, let request = reader.request,
              let document = reader.document, document.peekOpenLabel != nil else { return }
        expandPreview?(PreviewOpenRequest(target: request.target, peek: request.peek,
                                          handoff: document.anchor, asksPage: asksPage))
    }

    func hide() {
        closeEngineReader()
        isHidden = true
        host.rootView = nil
        reviewAnchors = [:]
    }

    private func closeEngineReader() {
        engineDelay?.cancel()
        engineDelay = nil
        engineReaderObservation = nil
        engineReader?.close()
        engineReader = nil
        engineRequest = nil
    }

    func show(_ row: PickerRow, rendered: PickerPeek? = nil, textSize: TextSize, store: PickerStore? = nil) {
        isHidden = false
        let request = store?.state.map { PickerPeekRequest(includePdf: nil, item: row.id, revision: $0.revision) }
        if engineRequest != request {
            closeEngineReader()
        }
        if engineRequest == nil, let request, let store, store.settled {
            engineRequest = request
            engineDelay = Task { [weak self, weak store] in
                try? await Task.sleep(for: .milliseconds(300))
                guard !Task.isCancelled, let self, let store, self.engineRequest == request else { return }
                self.engineDelay = nil
                let next = PreviewReader(client: store.previewClient,
                    request: PreviewOpenRequest(target: .item(row.id), peek: request.revision),
                    title: row.title, connectedPicker: store.previewConnection,
                    citeAdded: { [weak store] in store?.refreshAfterPreviewCitation(next: $0) })
                next.window = self.window
                next.asksInWindow = { [weak self] in self?.openReader(asksPage: true) }
                self.engineReader = next
                self.engineReaderObservation = next.$document.combineLatest(next.$error, next.$pageInfo, next.$status)
                    .dropFirst().sink { [weak self] _, _, _, _ in
                        DispatchQueue.main.async { [weak self] in self?.previewChanged?() }
                    }
                next.open(compact: true)
            }
        }
        let visibleReader = engineReader.flatMap { reader in
            reader.isReady || (reader.error != nil && reader.openFailure?.noPdf != true) ? reader : nil
        }
        let width = bounds.width
        let showPublication = store == nil || engineReader?.openFailure?.noPdf == true
        let current = host.rootView
        if showPublication != current?.showPublication || row != current?.row || rendered != current?.rendered || textSize != current?.textSize
            || width != current?.width || visibleReader !== current?.engineReader {
            host.rootView = PeekView(row: row, rendered: rendered, showPublication: showPublication, textSize: textSize, width: width,
                                     engineReader: visibleReader,
                                     keyboard: keyboard, openPreview: { [weak self] in self?.openReader() },
                                     close: { [weak store] in
                                         store?.togglePeek()
                                         store?.focusSearch()
                                     },
                                     copy: { [weak store] text in
                _ = store?.copyText(text)
            }, record: { [weak self] in self?.reviewAnchors = $0 })
        }
        setAccessibilityLabel([row.title, rendered?.heading].compactMap { $0 }.joined(separator: ", "))
    }
}

private struct PeekSentence: View {
    let match: PickerSentence
    let scale: PickerScale

    var body: some View {
        VStack(alignment: .leading, spacing: scale.tightSpacing) {
            Text(match.place).macTextStyle(.subheadline).foregroundStyle(supportingInk)
            Text(match.styled(selected: false)).macTextStyle(.title3).fontDesign(.serif)
                .lineSpacing(scale.tightSpacing).fixedSize(horizontal: false, vertical: true)
                .textSelection(.enabled).measured("sentence")
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .environment(\.pickerScale, scale)
    }
}

private enum PeekControl { case open, cite }

/// Where the keyboard is among the paper's buttons. The pane is its own host, outside the picker's focus.
@MainActor
private final class PeekKeyboard {
    var focus: FocusState<PeekControl?>.Binding?
}

private struct PeekView: View {
    let row: PickerRow
    let rendered: PickerPeek?
    let showPublication: Bool
    @State private var showingMenu = false
    let textSize: TextSize
    let width: CGFloat
    let engineReader: PreviewReader?
    let keyboard: PeekKeyboard
    let openPreview: () -> Void
    let close: () -> Void
    let copy: (String) -> Void
    let record: ([PickerStore.Anchor: CGRect]) -> Void

    private var scale: PickerScale { PickerScale(textSize) }

    var body: some View {
        if let engineReader {
            PeekEngineView(reader: engineReader, metadata: AnyView(metadata), match: rendered?.sentence, width: width, scale: scale,
                           keyboard: keyboard, openPreview: openPreview)
        } else {
            ScrollView { metadata }
                .scrollBounceBehavior(.basedOnSize)
                .frame(width: width, alignment: .top)
                .onPreferenceChange(AnchorFrames.self, perform: record)
        }
    }

    private var metadata: some View {
        content
            .environment(\.pickerScale, scale)
    }

    private var content: some View {
        VStack(alignment: .leading, spacing: scale.tightSpacing) {
            HStack(alignment: .firstTextBaseline) {
                Text(row.title).macTextStyle(.headline).fixedSize(horizontal: false, vertical: true)
                    .measured("title")
                Spacer(minLength: 0)
                if let rendered {
                    Button { showingMenu.toggle() } label: {
                        Image(systemName: "ellipsis.circle").macTextStyle(.body)
                    }
                    .buttonStyle(.borderless)
                    .accessibilityLabel([PickerWords.text(.details), rendered.heading].joined(separator: ", "))
                    .popover(isPresented: $showingMenu) { menu(rendered) }
                }
                RowButton(symbol: "xmark", label: .formatBackToReferences, ink: .secondary, perform: close)
            }
            let byline = [row.authors.joined(separator: ", "), row.year, row.journal]
                .compactMap { $0 }.filter { !$0.isEmpty }
            if !byline.isEmpty {
                Text(verbatim: RowByline.line(byline, direction))
                    .macTextStyle(.subheadline).foregroundStyle(supportingInk)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if engineReader == nil, let match = rendered?.sentence {
                PeekSentence(match: match, scale: scale)
            } else if showPublication, let lines = rendered?.publication, !lines.isEmpty {
                Divider()
                ForEach(lines.indices, id: \.self) { index in
                    Text(verbatim: lines[index]).macTextStyle(.body)
                        .fixedSize(horizontal: false, vertical: true).textSelection(.enabled)
                }
            }
        }
        .padding(.horizontal, scale.inset)
        .padding(.vertical, scale.columnGap)
        .frame(maxWidth: .infinity, alignment: .leading)
        .onChange(of: row.id) { showingMenu = false }
    }

    @Environment(\.layoutDirection) private var direction

    // A scrollable menu keeps the entire formatted entry selectable even at large text sizes.
    private func menu(_ peek: PickerPeek) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: scale.spacing) {
                if let engineReader { PeekOpenElsewhere(reader: engineReader) }
                Text(peek.heading).macTextStyle(.headline)
                ForEach(peek.menu.indices, id: \.self) { index in
                    switch peek.menu[index] {
                    case .key:
                        if let key = row.citationKey {
                            part(PickerWords.text(.peekKey), text: key, action: .copyKey) {
                                Text(verbatim: key).macTextStyle(.body, monospaced: true)
                            }
                        }
                    case .citation:
                        if let value = peek.citation { formatted(value, action: .copyCitation) }
                    case .bibliography:
                        if let value = peek.entry { formatted(value, action: .copyEntry) }
                    case .note:
                        if let note = peek.note {
                            Text(verbatim: note).macTextStyle(.subheadline).textSelection(.enabled)
                        }
                    case .history:
                        if let places = peek.history, !places.isEmpty { PeekReferenceHistory(places: places) }
                    }
                }
            }
            .padding(scale.inset)
        }
        .frame(width: width, height: min(420, width * 1.2))
    }

    private func formatted(_ value: PickerPeekText, action: PickerWord) -> some View {
        part(value.label, text: value.text, action: action) {
            Text(CitationText.styled(value.display, fallback: value.text, scale: scale, singleLine: false))
        }
    }

    private func part<V: View>(_ label: String, text: String, action: PickerWord,
                               @ViewBuilder value: () -> V) -> some View {
        HStack(alignment: .firstTextBaseline) {
            VStack(alignment: .leading) {
                Text(label).macTextStyle(.subheadline).foregroundStyle(supportingInk)
                value().textSelection(.enabled).fixedSize(horizontal: false, vertical: true)
            }
            Spacer()
            RowButton(symbol: "document.on.document", label: action, ink: .secondary) { copy(text) }
        }
    }
}

/// Which paper it is and the sentence the search found, large enough to read at a glance. The page would
/// be too small to read here and is one press away. Without a sentence the page itself stands here.
private struct PeekEngineView: View {
    @ObservedObject var reader: PreviewReader
    let metadata: AnyView
    let match: PickerSentence?
    let width: CGFloat
    let scale: PickerScale
    let keyboard: PeekKeyboard
    let openPreview: () -> Void
    @Environment(\.displayScale) private var displayScale
    @State private var tile: CGImage?
    /// The part of the page's width its words take, so Peek spends no room on empty margins.
    @State private var print: ClosedRange<CGFloat> = 0...1
    @State private var drawFailed = false

    private static let found = "found"

    private static func pageHeight(_ reader: PreviewReader, width: CGFloat) -> CGFloat {
        guard let size = reader.pageInfo[reader.current.page]?.canvas.size, size.width > 0 else { return width * 1.3 }
        return (width * size.height / size.width).rounded(.up)
    }

    var body: some View {
        VStack(spacing: 0) {
            metadata
            if let match {
                ScrollView { PeekSentence(match: match, scale: scale).padding(.horizontal, scale.inset) }
                    .scrollBounceBehavior(.basedOnSize)
            } else if let words = reader.document?.anchor.hit?.sentence {
                ScrollView { sentence(words) }.scrollBounceBehavior(.basedOnSize)
            } else {
                pageOrFailure
            }
            if let document = reader.document {
                PeekFooter(reader: reader, document: document, scale: scale, keyboard: keyboard, openPreview: openPreview)
            }
        }
    }

    private var pageOrFailure: some View {
        ScrollViewReader { proxy in
            ScrollView {
                if let document = reader.document {
                    page(document)
                        .task(id: document.doc) {
                            let height = Self.pageHeight(reader, width: width)
                            do {
                                // A small drawing finds the margins, then the page is drawn once at its real size.
                                let small = try await reader.thumbnail(reader.current.page, in: document.doc,
                                    backingScale: 1, edge: 260, prefetch: false)
                                let found = Self.printed(small)
                                let whole = try await reader.thumbnail(reader.current.page, in: document.doc,
                                    backingScale: displayScale,
                                    edge: max(width, height) / (found.upperBound - found.lowerBound), prefetch: false)
                                (tile, print) = (whole, found)
                            } catch {
                                if !Task.isCancelled { drawFailed = true }
                            }
                            // A passage the search found is what Peek was opened for.
                            if document.anchor.hit?.rects.isEmpty == false { proxy.scrollTo(Self.found, anchor: .center) }
                        }
                } else if reader.error != nil {
                    PreviewOpenFailureView(reader: reader, compact: true)
                }
            }
            .scrollBounceBehavior(.basedOnSize)
        }
    }

    private func sentence(_ words: [PreviewWireWords]) -> some View {
        let line = PickerSentence.styled(words, selected: false)
        return Button(action: openPreview) {
            Text(line).macTextStyle(.title3).fontDesign(.serif).lineSpacing(scale.tightSpacing)
                .multilineTextAlignment(.leading)
                .fixedSize(horizontal: false, vertical: true)
                .measured("sentence")
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(reader.document?.peekOpenLabel ?? "")
        .environment(\.pickerScale, scale)
        .padding(.horizontal, scale.inset)
        .padding(.bottom, scale.columnGap)
    }

    /// Where the page's print begins and ends across it, with a little air on both sides.
    private static func printed(_ page: CGImage) -> ClosedRange<CGFloat> {
        let across = 200, down = 260
        var grey = [UInt8](repeating: 255, count: across * down)
        let drawn = grey.withUnsafeMutableBytes { bytes -> Bool in
            guard let context = CGContext(data: bytes.baseAddress, width: across, height: down, bitsPerComponent: 8,
                                          bytesPerRow: across, space: CGColorSpaceCreateDeviceGray(),
                                          bitmapInfo: CGImageAlphaInfo.none.rawValue) else { return false }
            context.interpolationQuality = .medium
            context.draw(page, in: CGRect(x: 0, y: 0, width: across, height: down))
            return true
        }
        let inked = (0..<across).filter { x in (0..<down).contains { grey[$0 * across + x] < 235 } }
        guard drawn, let first = inked.first, let last = inked.last else { return 0...1 }
        let air: CGFloat = 0.03, whole = CGFloat(across)
        let left = max(0, CGFloat(first) / whole - air), right = min(1, CGFloat(last + 1) / whole + air)
        // A page with little on it keeps its look, and a page without margins stays whole.
        guard right - left > 0.6, right - left < 0.95 else { return 0...1 }
        return left...right
    }

    /// As wide as Peek, less a scroll bar that always shows.
    private func page(_ document: PreviewDocumentInfo) -> some View {
        let height = Self.pageHeight(reader, width: width)
        let zoom = 1 / (print.upperBound - print.lowerBound)
        return Color.clear
            .aspectRatio(width / (height * zoom), contentMode: .fit)
            .overlay {
                GeometryReader { place in
                    sheet(document)
                        .frame(width: place.size.width * zoom, height: place.size.height)
                        .offset(x: -place.size.width * zoom * print.lowerBound)
                }
            }
            .clipped()
            .accessibilityHidden(tile != nil)
    }

    private func sheet(_ document: PreviewDocumentInfo) -> some View {
        Color.white
            .overlay {
                if let tile {
                    Image(decorative: tile, scale: min(2, displayScale)).resizable()
                    marks(document)
                } else if drawFailed {
                    Text(reader.word("error-page")).foregroundStyle(.black.secondary)
                } else {
                    ProgressView().controlSize(.small).environment(\.colorScheme, .light)
                }
            }
    }

    /// What was marked in Zotero on this page, and the passage the search found.
    private func marks(_ document: PreviewDocumentInfo) -> some View {
        let found = document.anchor.hit?.rects.map(\.canvas) ?? []
        return GeometryReader { place in
            let size = reader.pageInfo[reader.current.page]?.canvas.size ?? place.size
            let across = place.size.width / max(1, size.width), down = place.size.height / max(1, size.height)
            ForEach(Array((reader.marks[Int(reader.current.page)] ?? []).enumerated()), id: \.offset) { _, mark in
                bar(mark.rect, PreviewCanvasMark.color(mark.color) ?? .systemYellow, across, down)
            }
            ForEach(Array(found.enumerated()), id: \.offset) { _, rect in bar(rect, .systemYellow, across, down) }
            if let first = found.first {
                Color.clear.frame(width: 1, height: first.height * down).id(Self.found)
                    .padding(.top, first.minY * down)
            }
        }
        .allowsHitTesting(false)
    }

    private func bar(_ rect: CGRect, _ color: NSColor, _ across: CGFloat, _ down: CGFloat) -> some View {
        Rectangle().fill(Color(nsColor: color).opacity(0.34))
            .frame(width: rect.width * across, height: rect.height * down)
            .offset(x: rect.minX * across, y: rect.minY * down)
    }
}

/// The paper in another app, for the one menu of the pane.
private struct PeekOpenElsewhere: View {
    @ObservedObject var reader: PreviewReader

    var body: some View {
        if let document = reader.document {
            HStack {
                if document.offers(.zotero) { Button(reader.word("open-zotero")) { reader.act(.zotero) } }
                Button(reader.word("open-in")) { reader.act(.open) }
            }
            Divider()
        }
    }
}

/// On one line with the picker's own buttons, and as large.
private struct PeekFooter: View {
    @ObservedObject var reader: PreviewReader
    let document: PreviewDocumentInfo
    let scale: PickerScale
    let keyboard: PeekKeyboard
    let openPreview: () -> Void
    @FocusState private var focused: PeekControl?

    var body: some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
            Divider()
            if let status = reader.status {
                Text(status).macTextStyle(.subheadline).foregroundStyle(supportingInk)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, DesignTokens.gapGroup)
            }
            ViewThatFits(in: .horizontal) {
                HStack(spacing: DesignTokens.gapRelated) { pageMenu; open; cite }
                VStack(alignment: .leading) {
                    pageMenu
                    HStack { open; cite }
                }
                VStack(alignment: .leading) { pageMenu; open; cite }
            }
            .controlSize(scale.footerControlSize)
            .padding(.horizontal, scale.inset)
            .padding(.bottom, scale.rowInset)
        }
        .fixedSize(horizontal: false, vertical: true)
        .onAppear { keyboard.focus = $focused }
        .onDisappear { keyboard.focus = nil }
    }

    @ViewBuilder private var open: some View {
        if let label = document.peekOpenLabel {
            Button(label, action: openPreview).pickerKeyboardFocus(activate: openPreview).focused($focused, equals: .open)
        }
    }

    private var cite: some View {
        Button(reader.citeLabel ?? reader.word("cite-page"), action: reader.cite).disabled(!reader.canCite)
            .pickerKeyboardFocus(enabled: reader.canCite, activate: reader.cite).focused($focused, equals: .cite)
    }

    private var pageMenu: some View {
        HStack(spacing: DesignTokens.gapRelated) {
            let page = reader.pageInfo[reader.current.page]
            Text(reader.citation ?? reader.correction ?? "")
                .help(page?.indicator ?? "")
                .lineLimit(1).truncationMode(.middle)
                .foregroundStyle(supportingInk)
            Spacer(minLength: 0)
        }
    }
}

struct PeekReferenceHistory: View {
    let places: [String]

    var body: some View {
        DisclosureGroup(PickerWords.text(.readerRecentlyCited)) {
            ForEach(Array(places.enumerated()), id: \.offset) { _, place in
                Text(place).macTextStyle(.subheadline).foregroundStyle(supportingInk)
            }
        }
        .macTextStyle(.subheadline)
    }
}
