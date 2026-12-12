import AppKit
import SwiftUI

/// Metadata leaves the picker in charge of typing. The PDF can take the keyboard explicitly.
@MainActor
final class PeekPanel: NSPanel, NSWindowDelegate {
    private let host = NSHostingView<PeekView?>(rootView: nil)
    private(set) var reader: PeekPDFReader?
    private(set) var reviewAnchors: [PickerStore.Anchor: CGRect] = [:]
    var returnToSearch: (() -> Void)?
    var readerLostFocus: (() -> Void)?
    var runReaderShortcut: ((NSEvent) -> Bool)?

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

    override var canBecomeKey: Bool { reader != nil }

    /// ⌘+ (with or without Shift), ⌘−, Actual Size ⌘0 and Zoom to Fit ⌘9, as in Preview.
    private static let zoom: [String: PeekPDFReader.Zoom] = [
        "=": .larger, "+": .larger, "-": .smaller, "0": .actualSize, "9": .fitWidth,
    ]

    func windowDidResignKey(_ notification: Notification) { readerLostFocus?() }

    override func sendEvent(_ event: NSEvent) {
        if (firstResponder as? NSTextInputClient)?.hasMarkedText() == true {
            super.sendEvent(event)
            return
        }
        if let reader, event.type == .keyDown {
            let modifiers = event.modifierFlags.intersection([.command, .option, .control, .shift])
            if modifiers == .command, event.charactersIgnoringModifiers == "f" {
                reader.openFind()
                return
            }
            // Preview's zoom keys. The picker's text size keeps them while the picker has the keyboard.
            if modifiers.subtracting(.shift) == .command, let zoom = Self.zoom[event.charactersIgnoringModifiers ?? ""] {
                reader.zoom(zoom)
                return
            }
            if reader.findOpen, modifiers.isEmpty, event.characters == "\u{1b}" {
                reader.closeFind()
                return
            }
            if reader.findOpen, reader.findField?.hasFocus == true,
               modifiers.isEmpty || modifiers == .shift,
               event.specialKey == .carriageReturn || event.specialKey == .enter {
                reader.stepMatch(modifiers == .shift ? -1 : 1)
                return
            }
        }
        if event.type == .keyDown, runReaderShortcut?(event) == true { return }
        if let reader, event.type == .keyDown,
           event.modifierFlags.intersection([.command, .option, .control, .shift]).isEmpty {
            if event.characters == "\u{1b}" { returnToSearch?(); return }
            switch event.specialKey {
            case .carriageReturn, .enter:
                if !event.isARepeat { reader.cite() }
                return
            default: break
            }
            if (firstResponder as? NSTextView)?.isFieldEditor != true {
                switch event.specialKey {
                case .upArrow, .leftArrow, .pageUp: reader.step(-1); return
                case .downArrow, .rightArrow, .pageDown: reader.step(1); return
                default: break
                }
            }
        }
        super.sendEvent(event)
    }

    func hide() {
        reader?.close()
        reader = nil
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

    func show(_ row: PickerRow?, rendered: PickerPeek? = nil, beside picker: NSRect, textSize: TextSize,
              visibleFrame: (NSScreen) -> NSRect, store: PickerStore? = nil) {
        guard let row else {
            if host.rootView != nil { hide() }
            return
        }
        if reader?.row.id != row.id {
            reader?.close()
            reader = nil
        }
        if let pdf = rendered?.pdf, let store {
            if let reader, reader.source.uri == pdf.uri, reader.source.attachment == pdf.attachment {
                reader.updateSource(pdf)
            } else {
                reader?.close()
                reader = PeekPDFReader(row: row, source: pdf, store: store)
            }
            if let reader, let page = store.takePeekPage(for: pdf.uri) { reader.openPage(page) }
            if let reader, reader.history != (rendered?.history ?? []) { reader.history = rendered?.history ?? [] }
        } else if rendered != nil, reader != nil {
            if isKeyWindow { returnToSearch?() }
            reader?.close()
            reader = nil
        }
        let center = CGPoint(x: picker.midX, y: picker.midY)
        let display = NSScreen.screens.first { $0.frame.contains(center) } ?? NSScreen.main
        let area = display.map(visibleFrame) ?? picker
        let scale = PickerScale(textSize)
        let width = min(scale.popoverWidth + (reader == nil ? 0 : 8 * scale.columnGap), area.width)
        // Metadata is as tall as it reads, up to the display; the PDF reader keeps the screen's.
        let height: CGFloat
        if reader == nil {
            // Measured once per content: the picker's every change calls here, most of them leave Peek as it was.
            let key = Measured(row: row, rendered: rendered, textSize: textSize, width: width)
            let fitting = measured?.key == key ? measured!.height
                : NSHostingView(rootView: PeekView(row: row, rendered: rendered, textSize: textSize, width: width,
                                                  height: nil, reader: nil, copy: { _ in }, record: { _ in }))
                    .fittingSize.height.rounded(.up)
            measured = (key, fitting)
            height = min(fitting, area.height)
        } else {
            height = area.height
        }
        let current = host.rootView
        let metadataChanged = reader == nil && (row != current?.row || rendered != current?.rendered)
        if metadataChanged || textSize != current?.textSize
            || width != current?.width || height != current?.height || reader !== current?.reader {
            host.rootView = PeekView(row: row, rendered: rendered, textSize: textSize, width: width,
                                     height: height, reader: reader, copy: { [weak store] text in
                _ = store?.copyText(text)
            }, record: { [weak self] in self?.reviewAnchors = $0 })
        }
        (contentView as? FloatingSurface)?.refresh()
        let size = reader == nil ? CGSize(width: width, height: height) : host.fittingSize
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

extension EngineClient {
    func renderedPeek(_ request: PickerPeekRequest) async throws -> PickerPeek {
        while true {
            try Task.checkCancellation()
            let preview = try await peek(request)
            if !preview.pending { return preview }
            try await Task.sleep(for: .milliseconds(35))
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
    let reader: PeekPDFReader?
    let copy: (String) -> Void
    let record: ([PickerStore.Anchor: CGRect]) -> Void

    private var scale: PickerScale { PickerScale(textSize) }

    var body: some View {
        if let reader {
            PeekPDFReaderView(reader: reader, scale: scale, width: width, height: height ?? 0)
                .onPreferenceChange(AnchorFrames.self, perform: record)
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
                    .compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")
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
