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
                    if !event.isARepeat { engineReader.act(.cite) }
                    return
                }
            }
        }
        if event.type == .keyDown, runReaderShortcut?(event) == true { return }
        super.sendEvent(event)
    }

    func openReader() {
        guard let reader = engineReader, let document = reader.document, document.peekOpenLabel != nil else { return }
        expandPreview?(PreviewOpenRequest(target: reader.request.target, peek: reader.request.peek,
                                          handoff: document.anchor, pendingCitation: reader.takePage()?.page))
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
                    title: row.title, connectedPicker: { true },
                    citeAdded: { [weak store] in store?.refreshAfterPreviewCitation() })
                next.window = self
                self.engineReader = next
                self.engineReaderObservation = next.$document.combineLatest(next.$error).dropFirst().sink { [weak self] _, _ in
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
            reader.isReady || (reader.error != nil && reader.error != "preview-error-no-pdf") ? reader : nil
        }
        let width = min(scale.popoverWidth + (visibleReader != nil ? 8 * scale.columnGap : 0), area.width)
        // Metadata grows with content. Compact Preview has a fixed height within the display.
        let height: CGFloat
        if visibleReader == nil {
            // Measured once per content: the picker's every change calls here, most of them leave Peek as it was.
            let key = Measured(row: row, rendered: rendered, textSize: textSize, width: width)
            let fitting = measured?.key == key ? measured!.height
                : NSHostingView(rootView: PeekView(row: row, rendered: rendered, textSize: textSize, width: width,
                                                  height: nil, engineReader: nil, openPreview: {},
                                                  copy: { _ in }, record: { _ in }))
                    .fittingSize.height.rounded(.up)
            measured = (key, fitting)
            height = min(fitting, area.height)
        } else {
            height = min(area.height, 510)
        }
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
            PeekEngineView(reader: engineReader, metadata: AnyView(metadata), openPreview: openPreview)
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
        if let key = row.citationKey {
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

private struct PeekEngineView: View {
    @ObservedObject var reader: PreviewReader
    let metadata: AnyView
    let openPreview: () -> Void
    @Environment(\.displayScale) private var displayScale
    @State private var tile: CGImage?
    @State private var drawFailed = false

    var body: some View {
        VStack(spacing: 0) {
            ScrollView { metadata }
                .scrollBounceBehavior(.basedOnSize)
                .frame(maxHeight: 140)
            if let document = reader.document {
                Group {
                    if let tile {
                        markedTile(tile, document: document)
                    } else if drawFailed {
                        Text(reader.word("error-page")).foregroundStyle(.secondary)
                    } else {
                        ProgressView().controlSize(.small)
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: 240)
                .accessibilityHidden(tile != nil)
                .task(id: document.doc) {
                    do {
                        tile = try await reader.thumbnail(reader.current.page, in: document.doc,
                            backingScale: displayScale, edge: 240, prefetch: false)
                    } catch {
                        if !Task.isCancelled { drawFailed = true }
                    }
                }
                VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
                    Text(reader.pageInfo[reader.current.page]?.indicator ?? "").monospacedDigit().lineLimit(1)
                    if let prompt = reader.prompt {
                        Text(prompt.question)
                        if let problem = prompt.problem { Text(problem).font(.callout).foregroundStyle(.secondary) }
                        HStack {
                            TextField(PickerWords.text(.readerPrintedPage), text: $reader.printed).onSubmit(reader.confirmPage)
                            Button(reader.word("use-page"), action: reader.confirmPage)
                            Button(PickerWords.text(.cancel), action: reader.cancelPage)
                        }
                    }
                    if let quote = document.anchor.quote, !quote.isEmpty {
                        Text(quote).font(.callout).textSelection(.enabled)
                    }
                    HStack {
                        if let label = document.peekOpenLabel { Button(label, action: openPreview) }
                        Button(reader.word("cite-page")) { reader.act(.cite) }.disabled(!reader.canCite)
                        Menu(PickerWords.text(.actionsTitle)) {
                            if document.zotero { Button(reader.word("open-zotero")) { reader.act(.zotero) } }
                            Button(reader.word("open-in")) { reader.act(.open) }
                        }
                    }
                }
                .padding(DesignTokens.gapRelated)
            } else if reader.error != nil {
                PreviewOpenFailureView(reader: reader, compact: true)
            }
        }
    }

    private func markedTile(_ tile: CGImage, document: PreviewDocumentInfo) -> some View {
        let page = reader.pageInfo[reader.current.page]
        let highlights = document.anchor.hit?.rects ?? []
        return Image(decorative: tile, scale: min(2, displayScale)).resizable().scaledToFit()
            .overlay {
                if let page {
                    GeometryReader { geometry in
                        let horizontal = geometry.size.width / page.canvas.size.width
                        let vertical = geometry.size.height / page.canvas.size.height
                        ForEach(Array(highlights.enumerated()), id: \.offset) { _, highlight in
                            let rect = highlight.canvas
                            Rectangle().fill(.yellow.opacity(0.35))
                                .frame(width: rect.width * horizontal, height: rect.height * vertical)
                                .position(x: rect.midX * horizontal, y: rect.midY * vertical)
                        }
                    }
                    .allowsHitTesting(false)
                }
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
