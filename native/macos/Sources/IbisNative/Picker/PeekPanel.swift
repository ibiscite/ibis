import AppKit
import Combine
import SwiftUI

/// Metadata leaves the picker in charge of typing. The PDF can take the keyboard explicitly.
@MainActor
final class PeekPanel: NSPanel, NSWindowDelegate {
    private let host = NSHostingView<PeekView?>(rootView: nil)
    private(set) var engineReader: PreviewReader?
    private var engineReaderObservation: AnyCancellable?
    private var engineRequest: PickerPeekRequest?
    private var engineDelay: Task<Void, Never>?
    /// Room to read a page beside the picker without covering the document behind it.
    private static let pageHeight: CGFloat = 720
    var hasReader: Bool { engineReader?.isReady == true }
    var loadingPreview: Bool { engineDelay != nil || (engineReader != nil && !hasReader && engineReader?.error == nil) }
    private(set) var reviewAnchors: [PickerStore.Anchor: CGRect] = [:]
    var returnToSearch: (() -> Void)?
    var readerLostFocus: (() -> Void)?
    var runReaderShortcut: ((NSEvent) -> Bool)?
    var previewChanged: (() -> Void)?
    var expandPreview: ((PreviewOpenRequest) -> Void)?

    init() {
        super.init(contentRect: NSRect(x: 0, y: 0, width: MacLayout.popoverWidth, height: 200),
                   styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: true)
        isFloatingPanel = true
        level = .floating
        isOpaque = false
        backgroundColor = .clear
        hasShadow = true
        hidesOnDeactivate = false
        isExcludedFromWindowsMenu = true
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        host.safeAreaRegions = []
        contentView = FloatingSurface(content: host)
        delegate = self
    }

    override var canBecomeKey: Bool { hasReader || engineReader?.error != nil }

    func windowDidResignKey(_ notification: Notification) { readerLostFocus?() }

    override func sendEvent(_ event: NSEvent) {
        if (firstResponder as? NSTextInputClient)?.hasMarkedText() == true {
            super.sendEvent(event)
            return
        }
        if let engineReader, engineReader.isReady, event.type == .keyDown {
            if engineReader.opensFullPreview(event) {
                if !event.isARepeat { openReader() }
                return
            }
            let modifiers = event.modifierFlags.intersection([.command, .option, .control, .shift])
            if modifiers.isEmpty {
                if event.keyCode == 53 { returnToSearch?(); return }
                if (event.keyCode == 36 || event.keyCode == 76), (firstResponder as? NSTextView)?.isFieldEditor != true {
                    if !event.isARepeat { engineReader.cite() }
                    return
                }
            }
        }
        if event.type == .keyDown, runReaderShortcut?(event) == true { return }
        super.sendEvent(event)
    }

    func openReader(asksPage: Bool = false) {
        guard let reader = engineReader, let document = reader.document, document.peekOpenLabel != nil else { return }
        expandPreview?(PreviewOpenRequest(target: reader.request.target, peek: reader.request.peek,
                                          handoff: document.anchor, asksPage: asksPage))
    }

    func hide() {
        closeEngineReader()
        parent?.removeChildWindow(self)
        orderOut(nil)
        host.rootView = nil
    }

    /// Shows the same reference the picker highlights, on its display.
    private struct Measured: Equatable {
        let row: PickerRow
        let rendered: PickerPeek?
        let textSize: TextSize
        let width: CGFloat
    }
    private var measured: (key: Measured, height: CGFloat)?

    private func closeEngineReader() {
        engineDelay?.cancel()
        engineDelay = nil
        engineReaderObservation = nil
        engineReader?.close()
        engineReader = nil
        engineRequest = nil
    }

    func show(_ row: PickerRow?, rendered: PickerPeek? = nil, beside picker: NSRect, textSize: TextSize,
              visibleFrame: (NSScreen) -> NSRect, store: PickerStore? = nil) {
        guard let row else {
            if host.rootView != nil { hide() }
            return
        }
        let request = store?.state.map { PickerPeekRequest(includePdf: nil, item: row.id, revision: $0.revision) }
        if engineRequest != request {
            if isKeyWindow { returnToSearch?() }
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
                    citeAdded: { [weak store] in store?.refreshAfterPreviewCitation() })
                next.window = self
                next.asksInWindow = { [weak self] in self?.openReader(asksPage: true) }
                self.engineReader = next
                self.engineReaderObservation = next.$document.combineLatest(next.$error, next.$pageInfo, next.$status)
                    .dropFirst().sink { [weak self] _, _, _, _ in
                        DispatchQueue.main.async { [weak self] in self?.previewChanged?() }
                    }
                next.open(compact: true)
            }
        }
        let center = CGPoint(x: picker.midX, y: picker.midY)
        let display = NSScreen.screens.first { $0.frame.contains(center) } ?? NSScreen.main
        let area = display.map(visibleFrame) ?? picker
        let scale = PickerScale(textSize)
        let visibleReader = engineReader.flatMap { reader in
            reader.isReady || (reader.error != nil && reader.openFailure?.noPdf != true) ? reader : nil
        }
        let width = min(scale.popoverWidth + (visibleReader != nil ? 8 * scale.columnGap : 0), area.width)
        // Measured once per content: the picker's every change calls here, most of them leave Peek as it was.
        let key = Measured(row: row, rendered: rendered, textSize: textSize, width: width)
        let details = measured?.key == key ? measured!.height
            : NSHostingView(rootView: PeekView(row: row, rendered: rendered, textSize: textSize, width: width,
                                              height: nil, engineReader: nil, openPreview: {},
                                              copy: { _ in }, record: { _ in }))
                .fittingSize.height.rounded(.up)
        measured = (key, details)
        // The details stay where they were when the PDF arrives, and Peek grows down with its page.
        let height = visibleReader == nil ? min(details, area.height)
            : min(details + PeekEngineView.height(of: visibleReader!, width: width), Self.pageHeight, area.height)
        let current = host.rootView
        if row != current?.row || rendered != current?.rendered || textSize != current?.textSize
            || width != current?.width || height != current?.height || visibleReader !== current?.engineReader {
            host.rootView = PeekView(row: row, rendered: rendered, textSize: textSize, width: width,
                                     height: height, engineReader: visibleReader,
                                     openPreview: { [weak self] in self?.openReader() },
                                     copy: { [weak store] text in
                _ = store?.copyText(text)
            }, record: { [weak self] in self?.reviewAnchors = $0 })
        }
        (contentView as? FloatingSurface)?.refresh()
        let size = CGSize(width: width, height: height)
        let frame = PanelPlacement.beside(size: size, anchor: picker, within: area,
                                         direction: NSApp.userInterfaceLayoutDirection)
        if self.frame != frame { setFrame(frame, display: true) }
        // Attached to the picker, Peek moves, hides and orders with it.
        if let owner = NSApp.windows.first(where: { $0 is PickerPanel && $0.frame == picker }), parent !== owner {
            parent?.removeChildWindow(self)
            owner.addChildWindow(self, ordered: .above)
        }
        let label = [row.title, rendered?.heading].compactMap { $0 }.joined(separator: ", ")
        if accessibilityLabel() != label { setAccessibilityLabel(label) }
        if !isVisible {
            let animate = !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
            alphaValue = animate ? 0 : 1
            orderFront(nil)
            if animate {
                NSAnimationContext.runAnimationGroup { context in
                    context.duration = 0.12
                    animator().alphaValue = 1
                }
            }
        }
    }
}

private struct PeekView: View {
    let row: PickerRow
    let rendered: PickerPeek?
    let textSize: TextSize
    let width: CGFloat
    /// Nil measures the metadata at its natural height.
    let height: CGFloat?
    let engineReader: PreviewReader?
    let openPreview: () -> Void
    let copy: (String) -> Void
    let record: ([PickerStore.Anchor: CGRect]) -> Void

    private var scale: PickerScale { PickerScale(textSize) }

    var body: some View {
        if let engineReader {
            PeekEngineView(reader: engineReader, metadata: AnyView(metadata), width: width, openPreview: openPreview)
                .frame(width: width, height: height)
        } else if let height {
            // Scrolls only when the entry is taller than the display.
            ScrollView { metadata }
                .scrollBounceBehavior(.basedOnSize)
                .frame(width: width, height: height, alignment: .top)
                .onPreferenceChange(AnchorFrames.self, perform: record)
        } else {
            metadata.frame(width: width)
        }
    }

    private var metadata: some View {
        content
            .environment(\.pickerScale, scale)
            .environment(\.backgroundMaterial, .regular)
    }

    /// The whole record (the row cuts it to a line), then one card with the
    /// key, citation and bibliography entry, each copied from one trailing
    /// column. Peek is as tall as this. Text starts at the picker's inset; the
    /// card sits one row inset from the panel's sides and bottom, as the
    /// picker's rows do.
    private var content: some View {
        VStack(alignment: .leading, spacing: scale.spacing) {
            VStack(alignment: .leading, spacing: scale.tightSpacing) {
                Text(row.title).macTextStyle(.headline).fixedSize(horizontal: false, vertical: true)
                    .measured("title")
                let byline = [row.authors.joined(separator: ", "), row.journal, row.year]
                    .compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: "\u{00a0}·\u{00a0}")
                if !byline.isEmpty {
                    Text(byline).macTextStyle(.subheadline).foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .padding(.horizontal, scale.inset)
            let parts = parts
            if !parts.isEmpty {
                Grid(alignment: .leading, horizontalSpacing: scale.spacing, verticalSpacing: scale.spacing) {
                    ForEach(parts.indices, id: \.self) { index in
                        if index > 0 { Divider() }
                        part(parts[index])
                    }
                }
                .padding(.vertical, scale.spacing)
                .pickerSurface(.card())
                .accessibilityElement(children: .contain)
                .accessibilityLabel(rendered?.heading ?? row.title)
            }
            if let note = rendered?.note {
                Text(note).macTextStyle(.subheadline).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.horizontal, scale.inset)
            }
            if let places = rendered?.history, !places.isEmpty {
                PeekReferenceHistory(places: places).padding(.horizontal, scale.inset)
            }
        }
        .padding(.top, scale.columnGap)
        // A card that ends Peek sits the same row inset from the bottom as from the sides.
        .padding(.bottom, cardEnds ? scale.rowInset : scale.columnGap)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private var cardEnds: Bool {
        !parts.isEmpty && rendered?.note == nil && (rendered?.history ?? []).isEmpty
    }

    private struct Part {
        let label: String
        let value: AnyView
        let copy: String
        let action: PickerWord
    }

    /// Key, Citation and Bibliography, in that order, as far as they exist.
    private var parts: [Part] {
        var parts: [Part] = []
        if let key = row.citationKey, key != row.title, key != rendered?.citation?.text, key != rendered?.entry?.text {
            parts.append(Part(label: PickerWords.text(.peekKey),
                              value: AnyView(Text(key).macTextStyle(.body, monospaced: true)),
                              copy: key, action: .copyKey))
        }
        for (value, action) in [(rendered?.citation, PickerWord.copyCitation), (rendered?.entry, .copyEntry)] {
            guard let value else { continue }
            parts.append(Part(label: value.label,
                              value: AnyView(Text(CitationText.styled(value.display, fallback: value.text,
                                                                      scale: scale, singleLine: false))),
                              copy: value.text, action: action))
        }
        return parts
    }

    /// A small label above its text; the copy button takes the trailing column.
    private func part(_ part: Part) -> some View {
        GridRow {
            VStack(alignment: .leading, spacing: 0) {
                Text(part.label)
                    .measured("part \(part.label)")
                    .macTextStyle(.subheadline)
                    .foregroundStyle(supportingInk)
                    .accessibilityAddTraits(.isHeader)
                part.value
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            copyButton(part.action, text: part.copy)
        }
    }

    private func copyButton(_ action: PickerWord, text: String) -> some View {
        RowButton(symbol: "document.on.document", label: action, ink: .secondary) { copy(text) }
        .allowsWindowActivationEvents()
    }
}

/// The details, then the page as wide as Peek, in one scroll; what can be done with the page stays below.
private struct PeekEngineView: View {
    @ObservedObject var reader: PreviewReader
    let metadata: AnyView
    let width: CGFloat
    let openPreview: () -> Void
    @Environment(\.displayScale) private var displayScale
    @State private var tile: CGImage?
    @State private var drawFailed = false

    private static let found = "found"

    /// What the page and its controls add below the details.
    static func height(of reader: PreviewReader, width: CGFloat) -> CGFloat {
        guard let document = reader.document else { return 120 }
        let footer = PeekFooter(reader: reader, document: document, openPreview: {}).frame(width: width)
        return pageHeight(reader, width: width) + NSHostingView(rootView: footer).fittingSize.height.rounded(.up)
    }

    private static func pageHeight(_ reader: PreviewReader, width: CGFloat) -> CGFloat {
        guard let size = reader.pageInfo[reader.current.page]?.canvas.size, size.width > 0 else { return width * 1.3 }
        return (width * size.height / size.width).rounded(.up)
    }

    var body: some View {
        VStack(spacing: 0) {
            ScrollViewReader { proxy in
                ScrollView {
                    metadata
                    if let document = reader.document {
                        page(document)
                            .task(id: document.doc) {
                                let height = Self.pageHeight(reader, width: width)
                                do {
                                    tile = try await reader.thumbnail(reader.current.page, in: document.doc,
                                        backingScale: displayScale, edge: max(width, height), prefetch: false)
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
            if let document = reader.document {
                PeekFooter(reader: reader, document: document, openPreview: openPreview)
            }
        }
    }

    /// As wide as Peek, less a scroll bar that always shows.
    private func page(_ document: PreviewDocumentInfo) -> some View {
        Color.white
            .aspectRatio(width / Self.pageHeight(reader, width: width), contentMode: .fit)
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
            .accessibilityHidden(tile != nil)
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

private struct PeekFooter: View {
    @ObservedObject var reader: PreviewReader
    let document: PreviewDocumentInfo
    let openPreview: () -> Void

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
            .padding(.horizontal, DesignTokens.gapGroup)
            .padding(.bottom, DesignTokens.gapRelated)
        }
        .fixedSize(horizontal: false, vertical: true)
    }

    @ViewBuilder private var open: some View {
        if let label = document.peekOpenLabel { Button(label, action: openPreview) }
    }

    private var cite: some View {
        Button(reader.word("cite-page"), action: reader.cite).disabled(!reader.canCite)
    }

    private var pageMenu: some View {
        HStack(spacing: DesignTokens.gapRelated) {
            let page = reader.pageInfo[reader.current.page]
            Text(page?.short ?? "")
                .help(page?.indicator ?? "")
                .monospacedDigit().lineLimit(1).truncationMode(.tail)
                .foregroundStyle(supportingInk)
            Spacer(minLength: 0)
            Menu {
                if document.zotero { Button(reader.word("open-zotero")) { reader.act(.zotero) } }
                Button(reader.word("open-in")) { reader.act(.open) }
            } label: {
                Image(systemName: "ellipsis.circle").accessibilityLabel(PickerWords.text(.actionsTitle))
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .help(PickerWords.text(.actionsTitle))
            .fixedSize()
        }
    }
}

struct PeekReferenceHistory: View {
    let places: [String]

    var body: some View {
        DisclosureGroup(PickerWords.text(.readerRecentlyCited)) {
            ForEach(Array(places.enumerated()), id: \.offset) { _, place in
                Text(place).macTextStyle(.subheadline).foregroundStyle(.secondary)
            }
        }
        .macTextStyle(.subheadline)
    }
}
