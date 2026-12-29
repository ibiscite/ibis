import AppKit
import SwiftUI

private struct SavedHighlights: View {
    let value: PickerHighlights
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapGroup) {
            Text(verbatim: value.title).macTextStyle(.title3).accessibilityAddTraits(.isHeader)
            ScrollView {
                LazyVStack(alignment: .leading, spacing: DesignTokens.gapSection) {
                    Text(verbatim: value.reference).macTextStyle(.headline)
                    if let message = value.message {
                        Text(verbatim: message).macTextStyle(.body)
                    }
                    ForEach(value.marks.indices, id: \.self) { index in
                        let mark = value.marks[index]
                        VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
                            if let page = mark.page {
                                Text(verbatim: page).macTextStyle(.subheadline).foregroundStyle(.secondary)
                            }
                            Text(verbatim: mark.quote).macTextStyle(.body)
                            if let comment = mark.comment {
                                Text(verbatim: comment).macTextStyle(.subheadline).foregroundStyle(.secondary)
                            }
                        }
                    }
                }
                .textSelection(.enabled)
            }
            Button(PickerWords.text(.closeWindow)) { dismiss() }
                .keyboardShortcut(.cancelAction)
                .frame(maxWidth: .infinity, alignment: .trailing)
        }
        .padding(DesignTokens.gapPage)
        .frame(width: CGFloat(LayoutTokens.pickerCompactMacWidth), height: CGFloat(LayoutTokens.sheetHeight))
    }
}

/// The words of a saved web page, e-book or document. Verbatim text only: no markup, links or web view.
private struct ReadingView: View {
    let value: PickerReading
    let turn: (UInt64) -> Void
    let openOriginal: () -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapGroup) {
            Text(verbatim: value.title).macTextStyle(.title3).accessibilityAddTraits(.isHeader)
            ScrollView {
                VStack(alignment: .leading, spacing: DesignTokens.gapSection) {
                    VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
                        Text(verbatim: value.reference).macTextStyle(.headline)
                        if let file = value.file {
                            Text(verbatim: file).macTextStyle(.subheadline).foregroundStyle(.secondary)
                        }
                        Text(verbatim: value.note).macTextStyle(.subheadline).foregroundStyle(.secondary)
                    }
                    if !value.text.isEmpty { Text(verbatim: value.text).macTextStyle(.body) }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .textSelection(.enabled)
            }
            // Another part starts at its top.
            .id(value.position)
            if let position = value.position {
                HStack {
                    if let previous = value.previous {
                        Button(previous.label) { turn(previous.part) }
                    }
                    Spacer()
                    Text(verbatim: position).macTextStyle(.subheadline).foregroundStyle(.secondary)
                    Spacer()
                    if let next = value.next {
                        Button(next.label) { turn(next.part) }
                    }
                }
            }
            HStack {
                if let open = value.open {
                    Button(open) {
                        dismiss()
                        openOriginal()
                    }
                }
                Spacer()
                Button(PickerWords.text(.closeWindow)) { dismiss() }
                    .keyboardShortcut(.cancelAction)
            }
        }
        .padding(DesignTokens.gapPage)
        .frame(width: CGFloat(LayoutTokens.pickerCompactMacWidth), height: CGFloat(LayoutTokens.sheetHeight))
    }
}

struct PickerView: View {
    @ObservedObject var store: PickerStore
    @FocusState private var focusedControl: PickerControl?
    @Environment(\.colorSchemeContrast) private var contrast
    @State private var width = CGFloat(LayoutTokens.pickerMacWidth)

    // Compactness reflects the room available for controls at this text size.
    private func collapses(_ role: CollapseRole) -> Bool {
        role.rawValue <= CollapseRole.sample.rawValue &&
        width <= CGFloat(LayoutTokens.pickerCompactMacWidth) * scale.bodyPoints / PickerScale(.default).bodyPoints
    }
    private var scale: PickerScale { PickerScale(store.textSize) }

    var body: some View {
        if let verification = store.citationVerification {
            CitationVerificationView(model: verification, maxHeight: store.heightLimit) {
                store.panel?.closeCitationVerification()
            }
            .anchor(.emptyBody)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxHeight: .infinity, alignment: .top)
            .onPreferenceChange(AnchorFrames.self) { store.measure($0) }
            .environment(\.pickerScale, scale)
            .tint(store.accent.pickerColor(contrast))
        } else {
            picker
                .sheet(isPresented: Binding(
                    get: { store.savedHighlights != nil },
                    set: { if !$0 { store.savedHighlights = nil } }
                ), onDismiss: { store.restoreSearchFocus() }) {
                    if let value = store.savedHighlights {
                        SavedHighlights(value: value)
                            .environment(\.pickerScale, scale)
                    }
                }
                .sheet(isPresented: Binding(
                    get: { store.reading != nil },
                    set: { if !$0 { store.closeReading() } }
                ), onDismiss: { store.restoreSearchFocus() }) {
                    if let value = store.reading {
                        ReadingView(value: value, turn: { part in
                            store.send(.readAttachment(attachment: value.attachment, item: value.item, part: part))
                        }, openOriginal: {
                            store.send(.openAttachment(attachment: value.attachment, item: value.item))
                        })
                        .environment(\.pickerScale, scale)
                    }
                }
        }
    }

    @ViewBuilder private var pickerBody: some View {
        if let mode = store.formatMode {
            PickerFormatChooser(store: store, mode: mode, compact: collapses(.sample))
        } else if store.keyboardHelpOpen, let keys = store.screen?.keys {
            PickerKeyboardHelp(keys: keys, title: store.title(.keyboardHelp), room: store.heightLimit
                               - store.measurements.chromeHeight) {
                store.keyboardHelpOpen = false
                store.focusSearch()
            }
                .anchor(.emptyBody)
                .anchor(.results)
        } else {
            if store.citationDetailsOpen {
                PickerCitationDetails(store: store)
                Spacer(minLength: 0).fillsPicker()
            } else if let empty = store.screen?.empty {
                EmptyStateView(state: empty, store: store, focus: $focusedControl)
                    .anchor(.emptyBody)
                    .anchor(.results)
                Spacer(minLength: 0).fillsPicker()
            } else if store.showsList {
                ResultsList(store: store)
                    .anchor(.results)
                    .fillsPicker(least: store.firstRowHeight)
            } else {
                Spacer(minLength: 0).fillsPicker()
            }
            VStack(spacing: 0) {
                // Outside the list, so a long list never scrolls the card away from its row.
                if !store.citationDetailsOpen, store.showsList, let row = store.flaggedRow, let flag = row.flag {
                    PickerFlagCard(row: row.id, flag: flag, store: store).padding(.top, scale.spacing)
                }
                // Typing hides this action. Let the list grow at its bottom so the first row stays put.
                if let label = store.documentCheckLabel {
                    let shown = store.openDocument
                    Button(label) { store.checkPickerDocument(shown: shown) }
                        .buttonStyle(.link)
                        .lineLimit(1)
                        .truncationMode(.middle)
                        .help(label)
                        .anchor(.documentCheck)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .pickerTextColumn()
                        .padding(.vertical, scale.tightSpacing)
                }
                PickerShelfRegion(store: store, focus: $focusedControl, compact: collapses(.tools))
            }
            .anchor(.footerChrome)
        }
    }

    private var picker: some View {
        VStack(spacing: 0) {
            header
                .anchor(.searchChrome)
            // Fill the opening even with no results. Only an exceptionally
            // tall card or wrapped footer should need this outer scroller.
            GeometryReader { room in
                ScrollView {
                    PickerColumn(room: room.size.height) { pickerBody }
                }
                .scrollBounceBehavior(.basedOnSize)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        .dropDestination(for: URL.self, isEnabled: !store.choosingLibrary && !store.isDelivering && !store.formatMenuOpen) { urls, _ in
            store.drop(urls)
        }
        .onPreferenceChange(AnchorFrames.self) { store.measure($0) }
        .environment(\.pickerScale, scale)
        .tint(store.accent.pickerColor(contrast))
        .buttonBorderShape(.capsule)
        .onChange(of: store.showsFooter) { _, shown in
            if !shown { store.closeFormatMenu() }
        }
        .onChange(of: store.citationDetailsOpen) { _, open in
            guard !open else { return }
            // The departing editor can clear the AppKit responder set during Escape.
            DispatchQueue.main.async {
                if !store.citationDetailsOpen, focusedControl == nil { store.restoreSearchFocus() }
            }
        }
        .onChange(of: store.searchHint?.opening, initial: true) { _, _ in store.searchHintShown() }
        .onAppear { store.panel?.keyboardFocus = $focusedControl }
        .onDisappear { store.panel?.keyboardFocus = nil }
        .onChange(of: focusedControl) { previous, next in
            store.keyboardFocusMoved(from: previous)
            guard previous != nil, next == nil else { return }
            // SwiftUI can also clear the binding as the control leaves.
            // Let any new focus settle before returning to the AppKit field.
            Task { @MainActor in
                if focusedControl == nil, store.panel?.peek.hasKeyboard != true { store.restoreSearchFocus() }
            }
        }
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 0) {
            if store.searchVisible { SearchHeader(store: store, compact: collapses(.tools)) }
            if !store.formatMenuOpen && !store.citationDetailsOpen { referenceHeader }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    /// Lines and cards between the search and the body. Each keeps the search's
    /// own gap below it, so the rhythm holds whichever are shown.
    @ViewBuilder private var referenceHeader: some View {
        Group {
            if store.showsSearchOptions {
                PickerSearchOptions(store: store, focus: $focusedControl)
            }
            if let readsAs = store.headerNote {
                Text(readsAs).macTextStyle(.subheadline).foregroundStyle(supportingInk).lineLimit(1)
                    .measured("readsAs")
                    .pickerTextColumn()
            }
            if let highlight = store.highlightCard { highlightCard(highlight) }
            if let addition = store.screen?.addition {
                PickerAdditionView(addition: addition, store: store, focus: $focusedControl)
            }
        }
        .padding(.bottom, scale.spacing)
    }

    private func highlightCard(_ highlight: PickerSuggestion) -> some View {
        VStack(alignment: .leading, spacing: scale.tightSpacing) {
            Text(highlight.excerpt).macTextStyle(.subheadline).foregroundStyle(supportingInk).lineLimit(2)
                .measured("highlight")
                .frame(maxWidth: .infinity, alignment: .leading)
            HStack(alignment: .firstTextBaseline) {
                Text([highlight.page, highlight.citation].compactMap { $0 }.joined(separator: " · "))
                    .macTextStyle(.caption).foregroundStyle(supportingInk).lineLimit(1)
                Spacer()
                Button(PickerWords.text(.dismissSuggestion)) { store.send(.dismissSuggestion) }
                    .controlSize(scale.cardControlSize)
                Button(highlight.actionLabel) { [revision = store.state?.revision] in
                    if highlight.kind == .documentLibrary {
                        if let revision { store.send(.useDocumentLibrary(shown: revision)) }
                    } else {
                        store.send(.citeSuggestion(offer: highlight.offer))
                    }
                }
                .buttonStyle(.bordered)
                .controlSize(scale.cardControlSize)
            }
        }
        .pickerTextColumn()
    }
}

/// Stacks the picker's parts under the search. One part, the list or a gap, takes what the others
/// leave of the room. It is decided in one pass: a height worked out from measured parts in the
/// store could feed back into those parts.
private struct PickerColumn: Layout {
    let room: CGFloat

    struct Least: LayoutValueKey { static let defaultValue: CGFloat? = nil }

    private func heights(_ parts: Subviews, _ width: CGFloat?) -> [CGFloat] {
        let natural = parts.map { part in
            part[Least.self] == nil ? part.sizeThatFits(ProposedViewSize(width: width, height: nil)).height : 0
        }
        let rest = room - natural.reduce(0, +)
        return zip(parts, natural).map { part, height in part[Least.self].map { max($0, rest) } ?? height }
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        CGSize(width: proposal.replacingUnspecifiedDimensions().width,
               height: max(room, heights(subviews, proposal.width).reduce(0, +)))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var top = bounds.minY
        for (part, height) in zip(subviews, heights(subviews, bounds.width)) {
            part.place(at: CGPoint(x: bounds.midX, y: top), anchor: .top,
                       proposal: ProposedViewSize(width: bounds.width, height: height))
            top += height
        }
    }
}

extension View {
    func fillsPicker(least: CGFloat = 0) -> some View { layoutValue(key: PickerColumn.Least.self, value: least) }
}

// MARK: Search

private struct SearchHeader: View {
    @Environment(\.pickerLayout) private var scale
    @ObservedObject var store: PickerStore
    let compact: Bool

    var body: some View {
        let label = store.formatMenuOpen ? PickerWords.text(.searchFormats)
            : (store.screen?.searchPrompt ?? PickerWords.text(.search))
        let font = scale.searchFont
        // The query's text, not the field's edge, starts on the text column.
        PickerIconLine(textInset: NativeTextField.textInset) {
            SearchFieldGlyph(icon: store.searchIcon, font: font, format: store.formatMenuOpen)
                .anchor(.glyph, if: store.searchIcon != .none || store.formatMenuOpen)
                .gesture(WindowDragGesture().onEnded { _ in store.panel?.rememberPosition() })
                .allowsWindowActivationEvents()
        } content: {
            NativeTextField(
                text: store.formatMenuOpen ? store.formatQuery : store.displayedQuery,
                selectAllOnChange: !store.formatMenuOpen && store.state?.querySelected == true, focusOnAttach: true,
                placeholder: label, label: label, style: .launcher, font: font, trailingColumn: scale.iconWidth,
                trailingGap: scale.iconGap, hidesClearButton: store.keyboardHelpOpen,
                register: { store.searchField = $0 }, command: { store.formatMode?.handle($0) == true },
                menuItems: {
                    guard !store.formatMenuOpen, !store.inPalette else { return [] }
                    return [PickerActionId.suggestClipboard, .searchFromScreen].compactMap { id in
                        guard store.canRun(id) else { return nil }
                        return PickerMenuItem(store.title(id)) { store.run(id) }
                    }
                },
                composing: { store.composingSearch() }, change: { store.searchInput($0) }
            )
            .controlSize(scale.footerControlSize)
            .alignmentGuide(.firstTextBaseline) { NativeTextField.baseline(inHeight: $0.height, font: font) }
            .anchor(.query)
            .overlay(alignment: .trailing) {
                SearchTools(store: store, shown: store.query.isEmpty && !store.formatMenuOpen && !store.keyboardHelpOpen && !compact)
            }
        }
        .padding(.horizontal, scale.inset)
        // The same room above and below, so the line sits centred between the panel's edge and the
        // first row, and the glyph as far from the top as from the side.
        .padding(.vertical, scale.columnGap)
        .background {
            Color.clear.contentShape(Rectangle())
                .gesture(WindowDragGesture().onEnded { _ in store.panel?.rememberPosition() })
                .allowsWindowActivationEvents()
        }
    }
}

/// Small tools at the end of the empty search: they fade once typing starts, and
/// each keeps its shortcut and its place in Commands. The engine names them.
private struct SearchTools: View {
    @Environment(\.pickerLayout) private var scale
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @ObservedObject var store: PickerStore
    let shown: Bool
    private static let tools: [(PickerActionId, String)] = [
        (.chooseLibrary, "books.vertical"),
    ]

    var body: some View {
        HStack(spacing: scale.tightSpacing) {
            ForEach(Self.tools, id: \.0) { id, symbol in
                if let action = store.action(id) {
                    let key = store.key(for: id).map { " (\($0.glyph))" } ?? ""
                    Button { store.run(id) } label: {
                        // The field's own glyph size, as the leading magnifier draws it, in the Mac's 28 pt target.
                        Image(systemName: symbol).macTextStyle(.title3)
                            .frame(width: scale.iconWidth * 7 / 6, height: scale.iconWidth * 7 / 6)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.borderless)
                    .foregroundStyle(supportingInk)
                    .disabled(!store.canRun(id))
                    .help(action.description + key)
                    .accessibilityLabel(action.accessibleName)
                }
            }
        }
        .opacity(shown ? 1 : 0)
        .allowsHitTesting(shown)
        .accessibilityHidden(!shown)
        .animation(reduceMotion ? nil : .easeOut(duration: 0.15), value: shown)
    }
}

/// The PDF is rasterized by AppKit at the display's backing scale.
struct SearchFieldGlyph: View {
    @Environment(\.pickerLayout) private var scale
    let icon: SearchIcon
    let font: NSFont
    var format = false
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        // The transparent margins leave about three quarters of the PDF visible.
        let glyphHeight = font.pointSize * 1.4
        Group {
            if format {
                Image(systemName: "textformat").macTextStyle(.title3).foregroundStyle(.secondary)
            } else if icon == .bird, let image = PickerArt.image("pickerMark", in: scheme) {
                Image(nsImage: image).resizable().scaledToFit()
                    .frame(width: glyphHeight, height: glyphHeight)
            } else if icon != .none {
                Image(systemName: "magnifyingglass").macTextStyle(.title3).foregroundStyle(.secondary)
            } else {
                Color.clear
            }
        }
        .frame(width: scale.iconWidth, height: glyphHeight)
        .centredOnCaps(of: font)
        .accessibilityHidden(true)
    }
}

enum PickerArt {
    private static let images: [String: NSImage] = {
        guard let folder = Bundle.main.resourceURL?.appendingPathComponent("macos-picker"),
              let urls = try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)
        else { return [:] }
        return Dictionary(uniqueKeysWithValues: urls.compactMap { url in
            guard url.pathExtension == "pdf", let image = NSImage(contentsOf: url) else { return nil }
            return (url.deletingPathExtension().lastPathComponent, image)
        })
    }()

    static func image(_ name: String, in scheme: ColorScheme) -> NSImage? {
        images[scheme == .dark ? name + "-dark" : name]
    }
}

// MARK: Results

private struct ResultsList: View {
    @Environment(\.pickerLayout) private var scale
    @ObservedObject var store: PickerStore
    private var layout: PickerResultsLayout { store.resultsLayout }
    private var emphasizesSelection: Bool {
        store.isKey && !store.formatMenuOpen
            && store.explainingFormat == nil && store.editing == nil && !store.citationDetailsOpen
    }
    @State private var position = ScrollPosition()

    var body: some View {
        ScrollView(.vertical) {
            // The engine bounds the results. A regular stack gives the scroll
            // view exact offsets even when headings and rows differ in height.
            VStack(alignment: .leading, spacing: 0) {
                ForEach(Array(store.resultSections.enumerated()), id: \.offset) { index, section in
                    // The engine says which sections stand under a heading.
                    if section.heading != true {
                        EmptyView()
                    } else if let word = section.word, let title = section.title {
                        Button {
                            store.chooseWord(word)
                        } label: {
                            SectionHeading(title: title, note: section.more).contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .pickerTextColumn()
                    } else if let title = section.title {
                        // Commands stand under their job's heading while browsing; a looked-up work says
                        // whether it is already in a library.
                        SectionHeading(title: title).pickerTextColumn()
                    } else {
                        // A count helps only where the rows are a search's; the recent lists are short by design.
                        SectionHeading(title: section.kind.label,
                                       count: section.kind.countsMatches ? section.rows.count(where: \.isReference) : nil,
                                       note: index == 0 ? store.listNote : nil)
                            .pickerTextColumn()
                    }
                    ForEach(section.rows, id: \.id) { row in
                        resultRow(row).anchor(.referenceRow(row.id))
                    }
                }
                if let detail = store.screen?.referenceList?.detail {
                    ReferenceListRow(store: store, detail: detail)
                }
            }
            .anchor(.resultsContent)
            .background { PickerOverlayScroller().allowsHitTesting(false) }
        }
        .scrollEdgeEffectStyle(.soft, for: .bottom)
        .scrollIndicators(.automatic)
        .scrollPosition($position)
        .onScrollGeometryChange(for: CGFloat.self) { geometry in
            let maximumOffset = max(0, geometry.contentSize.height - geometry.containerSize.height)
            return min(max(0, geometry.visibleRect.minY), maximumOffset)
        } action: { _, offset in
            store.updateResultsOffset(offset, byUser: position.isPositionedByUser)
        }
        .onChange(of: store.revealRequest.map { min($0, layout.maximumOffset) }, initial: true) { _, target in
            guard let target else { return }
            position.scrollTo(y: target)
            if target == layout.offset { store.updateResultsOffset(target) }
        }
        .accessibilityLabel(PickerWords.text(store.inPalette ? .actionsTitle : .searchResults))
    }

    @ViewBuilder private func resultRow(_ row: PickerRow) -> some View {
        let highlighted = row.id == store.highlight
        if let command = row.command {
            if let action = store.action(command) {
                PickerPaletteRow(action: action, title: row.title, highlighted: highlighted, isKey: emphasizesSelection)
                    .onTapGesture { click(row) }
                    .accessibilityAction { if action.enabled { _ = store.runPalette(row: row.id) } }
                    .anchor(.selectedRow, if: highlighted)
            }
        } else {
            referenceRow(row, highlighted: highlighted)
        }
    }

    private func referenceRow(_ row: PickerRow, highlighted: Bool) -> some View {
        let added = store.isAdded(row.id)
        let referenceActions = row.isReference && !store.practicing
        return ResultRow(row: row, highlighted: highlighted, emphasized: highlighted && emphasizesSelection,
                         added: added, note: store.entry(row.id)?.note,
                         number: store.numbers ? layout.number(for: row.id) : nil,
                         size: store.density, showItemType: store.showItemType,
                         marksColumns: row.id == store.resultSections.first?.rows.first?.id,
                         showingPeek: store.peek == row.id,
                         actions: referenceActions ? RowActions(toggle: {
                                if !added { store.reportButton(.toggle) }
                                store.toggle(row.id)
                            }, peek: { store.togglePeek(row.id) }, page: store.action(.page)?.editTarget?.item == row.id ? { _ = store.run(.page) } : nil,
                            toggleKey: store.key(for: .toggle), peekKey: store.key(for: .peek),
                            fileDrag: store.offersReferenceFile(row.id) ? { store.referenceFileDrag(row.id) } : nil) : RowActions())
            .onTapGesture { click(row) }
            .accessibilityAction { click(row) }
            .onDrag { [revision = store.state?.revision] in store.citationDrag(item: row.id, revision: revision) }
            .contextMenu { if referenceActions { ReferenceMenu(store: store, item: row.id) } }
            .anchor(.selectedRow, if: highlighted)
    }

    private func click(_ row: PickerRow) {
        let event = NSApp.currentEvent
        if row.command != nil {
            _ = store.runPalette(row: row.id)
        } else if !store.practicing, event?.modifierFlags.contains(.command) == true {
            store.toggle(row.id)
        } else if store.doubleClickSends, (event?.clickCount ?? 1) >= 2 {
            store.deliverRow(row.id)
            return
        } else {
            store.highlight(row.id)
        }
        store.focusSearch(caretAtEnd: false)
    }
}

/// A scrollbar in the picker can come and go without moving the result rails.
/// With a mouse attached macOS prefers legacy scrollers, which take a column
/// from the rows; the system and SwiftUI both reapply that preference, so the
/// overlay style is set again whenever either might have changed it.
struct PickerOverlayScroller: NSViewRepresentable {
    func makeNSView(context: Context) -> View { View() }

    func updateNSView(_ view: View, context: Context) { view.overlay() }

    final class View: NSView {
        private var preference: NSObjectProtocol?

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            overlay()
            guard window != nil, preference == nil else { return }
            preference = NotificationCenter.default.addObserver(
                forName: NSScroller.preferredScrollerStyleDidChangeNotification, object: nil, queue: .main
            ) { [weak self] _ in
                // The scroll view applies the new preference first.
                Task { @MainActor in self?.overlay() }
            }
        }

        override func layout() {
            super.layout()
            overlay()
        }

        func overlay() {
            guard let scroll = enclosingScrollView else { return }
            if scroll.scrollerStyle != .overlay { scroll.scrollerStyle = .overlay }
            if !scroll.autohidesScrollers { scroll.autohidesScrollers = true }
        }

        deinit {
            if let preference { NotificationCenter.default.removeObserver(preference) }
        }
    }
}

/// A list's group heading on the text column: results, formats.
struct SectionHeading: View {
    @Environment(\.pickerLayout) private var scale
    let title: String
    var count: Int?
    /// What to know about the whole list. On the heading's line, so it moves no row.
    var note: String?

    var body: some View {
        HStack(spacing: scale.spacing) {
            Text(title).measured("heading \(title)").layoutPriority(1)
            if let count {
                Text(count.formatted(.number.locale(PickerWords.locale))).monospacedDigit().fontWeight(.regular)
                    .foregroundStyle(supportingInk).accessibilityHidden(true)
            }
            Spacer(minLength: 0)
            if let note {
                Text(note).measured("readsAs").fontWeight(.regular).foregroundStyle(supportingInk).lineLimit(1).help(note)
            }
        }
            .macTextStyle(.subheadline).fontWeight(.semibold).foregroundStyle(.primary)
            .padding(.vertical, scale.tightSpacing)
            .accessibilityAddTraits(.isHeader)
    }
}

private struct PickerPaletteRow: View {
    @Environment(\.pickerLayout) private var scale
    let action: PickerAction
    let title: String
    let highlighted: Bool
    let isKey: Bool

    var body: some View {
        let key = PickerActionKey(action.keys.first)?.glyph
        // Each command shows what it does at a glance, as an Actions menu does.
        PickerIconLine(alignment: .center) {
            Image(systemName: action.checked == true ? "checkmark" : action.symbol).macTextStyle(.body)
                .foregroundStyle(MacLayout.selectionInk(highlighted && isKey, otherwise: supportingInk))
                .accessibilityHidden(true)
        } content: {
            Text(title)
                .lineLimit(2)
                .measured("palette \(action.label)")
                .foregroundStyle(MacLayout.selectionInk(highlighted && isKey, otherwise: action.enabled ? .primary : .secondary))
        } trailing: {
            if let key {
                PickerKeycap(glyph: key, selected: highlighted && isKey)
            }
        }
        .fixedSize(horizontal: false, vertical: true)
        .pickerRow(fill: highlighted ? MacLayout.selection(isKey) : .clear, compact: true)
        .contentShape(Rectangle())
        .help(action.refusal?.text ?? action.description)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(title == action.label ? action.accessibleName : title)
        .accessibilityHint(action.refusal?.text ?? key ?? "")
        .accessibilityAddTraits(highlighted ? [.isSelected, .isButton] : .isButton)
    }
}

struct RowActions {
    var toggle: (() -> Void)?
    var peek: (() -> Void)?
    var page: (() -> Void)?
    var toggleKey: PickerActionKey?
    var peekKey: PickerActionKey?
    var fileDrag: (() -> NSItemProvider)?
    /// The toggle only removes, as in citation details.
    var removes = false
}

/// The result keeps its title on the search column and actions at the trailing edge.
struct ResultRow: View {
    @Environment(\.pickerLayout) private var scale
    let row: PickerRow
    let highlighted: Bool
    let emphasized: Bool
    let added: Bool
    let note: String?
    let number: Int?
    var size = Density.medium
    var showItemType = true
    /// The first row records where its icon and title sit for the gallery.
    var marksColumns = false
    var showingPeek = false
    var actions = RowActions()
    @State private var hovered = false

    @Environment(\.isFocused) private var focused
    @AccessibilityFocusState private var spokenFocus: Bool
    private var showsActions: Bool { hovered || highlighted || focused || spokenFocus }

    var body: some View {
        PickerIconLine(alignment: .center) {
            icon
        } content: {
            lines
        } trailing: {
            HStack(spacing: scale.tightSpacing) {
                if let fileDrag = actions.fileDrag {
                    Image(systemName: "paperclip")
                        .macTextStyle(.body).fontWeight(.medium)
                        .foregroundStyle(MacLayout.selectionInk(emphasized))
                        .frame(width: scale.iconWidth, height: scale.iconWidth)
                        .contentShape(Rectangle())
                        .help(PickerWords.text(.dragFile))
                        .accessibilityLabel(PickerWords.text(.dragFile))
                        .onDrag(fileDrag)
                }
                if let toggle = actions.toggle { toggleButton(toggle) }
                if let peek = actions.peek {
                    RowButton(symbol: showingPeek ? "eye.fill" : "eye", label: .peek,
                              ink: MacLayout.selectionInk(emphasized), animatesSymbol: false,
                              help: [PickerWords.text(.peek), actions.peekKey?.glyph].compactMap { $0 }.joined(separator: "  "),
                              showsSymbol: number == nil || actions.peekKey == nil,
                              perform: peek)
                        .anchor(.trailingRowAction, if: marksColumns)
                }
            }
            // The keys are drawn over the symbols and take no width, so a row's title never moves.
            .overlay(alignment: .trailing) {
                if number != nil {
                    HStack(spacing: scale.tightSpacing) {
                        if actions.toggle != nil, let key = actions.toggleKey { PickerKeycap(glyph: key.glyph, selected: emphasized) }
                        if actions.peek != nil, let key = actions.peekKey { PickerKeycap(glyph: key.glyph, selected: emphasized) }
                    }
                    .fixedSize()
                    .allowsHitTesting(false)
                    .accessibilityHidden(true)
                }
            }
            .opacity(showsActions ? 1 : 0)
            .allowsHitTesting(showsActions)
            .accessibilityHidden(!showsActions)
            .anchor(.referenceActions(row.id))
        }
        .pickerRow(fill: fill, compact: size == .small)
        .contentShape(Rectangle())
        .onHover { hovered = $0 }
        .help(tooltip)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(spokenLabel)
        .accessibilityFocused($spokenFocus)
        .accessibilityHint(number.map { "⌘\($0)" } ?? "")
        .accessibilityAddTraits(highlighted ? [.isSelected, .isButton] : .isButton)
        .accessibilityActions { accessibilityButtons }
    }

    private var icon: some View {
        Group {
            if let number {
                PickerKeycap(glyph: "⌘\(number)", selected: emphasized)
            } else if added {
                Image(systemName: "checkmark").macTextStyle(.body)
                    .anchor(.addedMark(row.id), if: ReviewState.requested != nil)
            } else if showItemType {
                Image(systemName: row.typeSymbol).macTextStyle(.body)
            } else {
                Color.clear
            }
        }
        .foregroundStyle(MacLayout.selectionInk(emphasized, otherwise: supportingInk))
        .frame(width: scale.iconWidth)
        .anchor(.rowIcon, if: marksColumns)
        .measured("row.icon \(row.id.key)")
    }

    /// What the search found inside the paper. It says why the row is here, so it leads.
    private var passage: PickerSentence? { row.sentence }

    /// One layout for all three sizes: the byline ends a small row's line and stands under a larger one's.
    private var lines: some View {
        let arrange = size == .small ? AnyLayout(HStackLayout(alignment: .firstTextBaseline, spacing: scale.spacing))
            : AnyLayout(VStackLayout(alignment: .leading, spacing: DesignTokens.gapTight))
        return ZStack(alignment: .leading) {
            if size == .large { threeLines }
            arrange { parts }
        }
        .layoutPriority(1)
    }

    /// Every large row is as high as one with a sentence.
    private var threeLines: some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
            Text(verbatim: " ").macTextStyle(.headline)
            Text(verbatim: " \n ").macTextStyle(.subheadline)
        }
        .hidden().accessibilityHidden(true)
    }

    @ViewBuilder private var parts: some View {
        HStack(alignment: .firstTextBaseline, spacing: scale.tightSpacing) {
            lead
                .lineLimit(size == .large && passage == nil && row.about == nil ? 2 : 1)
                .frame(maxWidth: row.flag == nil ? .infinity : nil, alignment: .leading)
                .anchor(.rowTitle, if: marksColumns)
                .anchor(.referenceTitle(row.id))
                .measured("row.title \(row.id.key)")
            if let flag = row.flag {
                Label(flag.title, systemImage: flag.kind.symbol)
                    .labelStyle(.titleAndIcon)
                    .lineLimit(1)
                    .macTextStyle(.subheadline)
                    .layoutPriority(1)
                    .anchor(.flagMark, if: ReviewState.requested != nil)
            }
        }
        .foregroundStyle(MacLayout.selectionInk(emphasized))
        .frame(maxWidth: .infinity, alignment: .leading)
        ZStack(alignment: .leading) {
            Text(verbatim: " ").hidden().accessibilityHidden(true)
            RowByline(parts: bylineParts, note: note, marks: row.marks, selected: emphasized)
                .measured("row.byline \(row.id.key)")
        }
        .macTextStyle(.subheadline)
        .foregroundStyle(MacLayout.selectionInk(emphasized, otherwise: supportingInk))
        // Long missing words share a small row with the title instead of pushing it out.
        .fixedSize(horizontal: size == .small && row.citation == nil && missing == nil, vertical: false)
        .frame(maxWidth: size == .small ? nil : .infinity, alignment: .leading)
        if size == .large, let passage {
            Text(passage.styled(selected: emphasized)).macTextStyle(.subheadline).lineLimit(1)
                .foregroundStyle(MacLayout.selectionInk(emphasized))
                .frame(maxWidth: .infinity, alignment: .leading)
        } else if size == .large, let about = row.about {
            Text(PickerSentence.marked(about, row.marks, selected: emphasized)).macTextStyle(.subheadline).lineLimit(1)
                .foregroundStyle(MacLayout.selectionInk(emphasized))
                .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    /// The sentence leads a row it found. A large row has room for it below its paper.
    private var lead: Text {
        if let citation = row.citation {
            return Text(CitationText.styled(citation, fallback: row.title, scale: scale, style: .headline))
        }
        guard let passage, size != .large else {
            return Text(PickerSentence.marked(row.title, row.marks, selected: emphasized)).font(scale.font(.headline))
        }
        return Text(passage.styled(selected: emphasized)).font(scale.font(.body))
    }

    /// The words a closest match lacks, which the engine keeps in every row size.
    private var missing: PickerLinePart? { row.lineParts.first { $0.priority == 3 } }

    /// A small row has room for who and when, and for what a closest match lacks. Under a sentence stands the paper it is from.
    var bylineParts: [PickerLinePart] {
        let who = [row.firstAuthor, row.year].compactMap { $0 }.joined(separator: ", ")
        // A whole citation made before says below it which works it has and how long ago.
        if row.citation != nil { return row.lineParts }
        // A suggested passage has no exact words to mark. Keep its warning in every row size.
        if let passage, !passage.words.contains(where: \.found) {
            let place = PickerLinePart(priority: 3, text: passage.place)
            if size == .small { return [place] }
            return [place, PickerLinePart(priority: 2, text: who), PickerLinePart(priority: 0, text: size == .large ? row.journal ?? "" : row.title)]
        }
        if size == .small {
            guard let missing else { return [PickerLinePart(priority: 1, text: who)] }
            return who.isEmpty ? [missing] : [PickerLinePart(priority: 2, text: who), missing]
        }
        guard let passage else { return row.lineParts }
        // The sentence itself says why the row is here, so the place it was published comes back.
        if size == .large {
            return zip([UInt64(2), 3, 0], [row.authors.joined(separator: ", "), row.year ?? "", row.journal ?? ""])
                .filter { !$1.isEmpty }.map { PickerLinePart(priority: $0, text: $1) }
        }
        return [PickerLinePart(priority: 2, text: who), PickerLinePart(priority: 0, text: row.title)]
            + [PickerLinePart(priority: 2, text: passage.place)]
    }

    @ViewBuilder private var accessibilityButtons: some View {
        if let toggle = actions.toggle { Button(PickerWords.text(added ? .removeNamed : .addNamed, row.title), action: toggle) }
        if let peek = actions.peek { Button(PickerWords.text(.peekNamed, row.title), action: peek) }
        if let page = actions.page { Button(PickerWords.text(.editPage), action: page) }
    }

    private var tooltip: String {
        let parts: [String] = [passage?.text ?? "", row.title, row.flag?.title ?? "", row.fullByline] + row.matchReasons + [row.citationKey ?? ""]
        return parts.filter { !$0.isEmpty }.joined(separator: "\n")
    }

    private var bylineKind: String? {
        switch row.itemType {
        case "dataset", "software": row.kindLabel
        default: nil
        }
    }

    var spokenLabel: String {
        var parts = [passage?.text, passage?.place, row.title, row.flag?.title].compactMap { $0 } + row.authors
        parts += [row.journal, bylineKind, note].compactMap { $0 }
        parts += row.matchReasons
        if let date = row.dateText { parts.append(date) }
        if added { parts.append(PickerWords.text(.cited)) }
        if bylineKind == nil { parts.append(row.kindLabel) }
        if let key = row.citationKey { parts.append(key) }
        return parts.filter { !$0.isEmpty }.joined(separator: ", ")
    }

    private var fill: Color {
        if highlighted { return MacLayout.selection(emphasized) }
        return hovered ? Color.primary.opacity(MacLayout.hoverOpacity) : .clear
    }

    private func toggleButton(_ toggle: @escaping () -> Void) -> some View {
        // The label names the action for VoiceOver; the tooltip adds its key.
        RowButton(symbol: actions.removes ? "minus.circle" : added ? "minus" : "plus", label: added ? .remove : .add,
                  ink: MacLayout.selectionInk(emphasized), animatesSymbol: false,
                  help: [PickerWords.text(added ? .remove : .add), actions.toggleKey?.glyph].compactMap { $0 }
                      .joined(separator: "  "),
                  showsSymbol: number == nil || actions.toggleKey == nil,
                  perform: toggle)
    }
}

/// The people, venue, date, locator and match reason share one byline.
struct RowByline: View {
    let parts: [PickerLinePart]
    let note: String?
    var marks: [PickerMark]?
    var selected = false
    @Environment(\.layoutDirection) private var direction

    var body: some View {
        HStack(spacing: 0) {
            ForEach(parts.indices, id: \.self) { index in
                let part = parts[index]
                let prefix = (index == 0 ? "" : " · ") + (direction == .rightToLeft ? "\u{200F}" : "\u{200E}")
                let line = PickerSentence.marked(part.text, marks, selected: selected)
                Text(AttributedString(prefix + "\u{2068}") + line + AttributedString("\u{2069}"))
                    .layoutPriority(Double(part.priority))
            }
            if let note {
                Text(verbatim: (parts.isEmpty ? "" : " · ") + Self.line([note], direction))
                    .layoutPriority(1)
            }
        }
        .lineLimit(1)
    }

    /// A direction mark sets the line in the layout's
    /// direction and each part is isolated, so the separators stay between the parts in either
    /// direction, whatever script each part is in.
    static func line(_ parts: [String], _ direction: LayoutDirection) -> String {
        let mark = direction == .rightToLeft ? "\u{200F}" : "\u{200E}"
        return mark + parts.map { "\u{2068}\($0)\u{2069}" }.joined(separator: " · ")
    }
}

/// The one icon-only button in the picker: a row's add and remove, Peek, and every dismiss ×.
struct RowButton: View {
    @Environment(\.pickerLayout) private var scale
    let symbol: String
    let label: PickerWord
    var ink: Color = .primary
    var animatesSymbol = true
    /// The tooltip, when it says more than the label, such as the key.
    var help: String?
    var showsSymbol = true
    let perform: () -> Void
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        let animate = animatesSymbol && !reduceMotion
        Button(action: perform) {
            Image(systemName: symbol).macTextStyle(.body).fontWeight(.medium)
                .foregroundStyle(ink)
                .contentTransition(animate ? .symbolEffect(.replace) : .identity)
                .animation(animate ? .default : nil, value: symbol)
                .opacity(showsSymbol ? 1 : 0)
                .frame(width: scale.iconWidth, height: scale.iconWidth)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(help ?? PickerWords.text(label))
        .accessibilityLabel(PickerWords.text(label))
    }
}

private extension PickerRow {
    var typeSymbol: String {
        switch (kind, itemType) {
        case (.article, _): "doc.text"
        case (.book, _): "book.closed"
        case (.chapter, _): "text.book.closed"
        case (.thesis, _): "graduationcap"
        case (.web, _): "globe"
        case (.report, _): "doc.richtext"
        case (.other, "legal_case"): "scalemass"
        case (.other, "legislation"), (.other, "bill"), (.other, "hearing"),
             (.other, "regulation"), (.other, "treaty"): "building.columns"
        case (.other, "broadcast"): "antenna.radiowaves.left.and.right"
        case (.other, "motion_picture"): "film"
        case (.other, "song"): "music.note"
        case (.other, "dataset"): "tablecells"
        case (.other, "software"): "chevron.left.forwardslash.chevron.right"
        case (.other, _): "doc"
        }
    }
}

extension PickerSectionKind {
    var label: String {
        let word: PickerWord = switch self {
        case .chosen: .chosenReferences
        case .best: .best
        case .closest: .closest
        case .citedHere: .citedHere
        case .recentlyAdded: .recentlyAdded
        case .pasted: .pasted
        }
        return PickerWords.text(word)
    }
}

// MARK: Status and empty states

private struct EmptyStateView: View {
    @Environment(\.pickerLayout) private var scale
    let state: PickerEmpty
    @ObservedObject var store: PickerStore
    let focus: FocusState<PickerControl?>.Binding

    var body: some View {
        Group {
            if state.kind != .newLibrary || state.primary != nil || state.secondary != nil {
                PickerStateCard(symbol: symbol, title: state.title, line: state.detail,
                                primary: state.primary.map(action), link: link,
                                prominent: store.screen?.enterAction == .recovery, showsKeys: store.numbers,
                                focus: state.kind == .noMatches ? focus : nil,
                                primaryControl: state.primary.map { .noMatch($0.id) },
                                controlSize: store.showsFooter ? nil : scale.footerControlSize,
                                surface: blocksLibrary ? .bare : .card)
            } else {
                Text(state.title).macTextStyle(.subheadline).foregroundStyle(supportingInk)
                    .pickerTextColumn()
            }
        }
        // Without the search above, the card keeps a row inset from the panel's top as from its sides.
        .padding(.top, store.searchVisible ? 0 : scale.rowInset)
        .padding(.bottom, scale.spacing)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private var link: PickerStateCard.Action? { state.secondary.map(action) }

    private var blocksLibrary: Bool {
        state.kind == .missing || state.kind == .unreadable
    }

    private func action(_ action: PickerAction) -> PickerStateCard.Action {
        if case .type(let query)? = action.intent {
            return .init(title: action.label, enabled: action.enabled, key: nil) { store.type(query) }
        }
        return .init(title: action.label, enabled: action.enabled, key: store.key(for: action.id)) {
            // Practice runs apart from the library; choosing one leaves it.
            if store.practicing, action.id == .chooseLibrary { store.choosePickerLibrary() }
            else { store.run(action.id) }
        }
    }

    private var symbol: String {
        switch state.kind {
        case .loading: "hourglass"
        case .practiceOffer, .practiceSearch: "quote.bubble"
        case .missing: "questionmark.folder"
        case .unreadable: "exclamationmark.triangle"
        case .noMatches: "magnifyingglass"
        case .newLibrary: "tray"
        }
    }
}

/// What the last online check found about the selected reference, with the page to read.
struct PickerFlagCard: View {
    let row: ItemRef
    let flag: PickerRowFlag
    @ObservedObject var store: PickerStore

    var body: some View {
        PickerStateCard(symbol: flag.kind.symbol, title: flag.title, line: flag.line,
                        primary: flag.action.map { action in
                            .init(title: action.label) { store.send(.rowAction(action: action.id, item: row)) }
                        })
    }
}

extension PickerRowFlagKind {
    var symbol: String {
        switch self {
        case .retraction: "exclamationmark.triangle"
        case .correction: "info.circle"
        case .unfinished: "pencil"
        case .deadLink: "personalhotspot.slash"
        }
    }
}

extension View {
    /// A text input inset into the picker's material.
    func pickerFieldSurface(_ scale: PickerScale) -> some View {
        padding(.horizontal, scale.tightSpacing)
            .padding(.vertical, scale.tightSpacing / 2)
            .background(.fill.tertiary, in: scale.innerCardShape)
    }
}

/// The page, the words before and after, and the form of one reference.
/// AppKit's pop-up normally skips keyboard focus when Keyboard Navigation is off.
private struct DetailMenu: NSViewRepresentable {
    let label: String
    let names: [String]
    let selected: Int
    let register: (NSPopUpButton) -> Void
    let choose: (Int) -> Void

    final class MenuButton: NSPopUpButton {
        override var acceptsFirstResponder: Bool { true }
        var choose: ((Int) -> Void)?
        @objc func changed() { choose?(indexOfSelectedItem) }
    }

    func makeNSView(context: Context) -> MenuButton {
        let button = MenuButton(frame: .zero, pullsDown: false)
        button.isBordered = false
        button.target = button
        button.action = #selector(MenuButton.changed)
        register(button)
        return button
    }

    func updateNSView(_ button: MenuButton, context: Context) {
        button.setAccessibilityLabel(label)
        if button.itemTitles != names {
            button.removeAllItems()
            button.addItems(withTitles: names)
        }
        button.selectItem(at: selected)
        button.choose = choose
    }
}

struct CitationFields: View {
    private var scale: PickerScale { PickerScale(store.textSize) }
    @ObservedObject var store: PickerStore
    let item: CitationTarget
    var showsTitle = false

    var body: some View {
        let entry = store.entry(item)
        let details = store.details(for: item)
        let options = store.catalog?.locators ?? []
        let term = store.locatorKind(for: item)
        let name = options.first { $0.term == term }?.name ?? PickerWords.text(.page)
        VStack(alignment: .leading, spacing: scale.spacing) {
            if showsTitle, let title = entry?.row.title {
                Text(title).macTextStyle(.headline).lineLimit(2).fixedSize(horizontal: false, vertical: true)
            }
            Form {
                LabeledContent {
                    NativeTextField(
                        text: details.locator?.value ?? "", focusOnAttach: true, label: name, style: .inset,
                        register: { store.locatorField = $0 },
                        clicked: { store.reportInput(.page, mouse: true) },
                        command: fieldCommand,
                        change: { value in store.changeLocator(item, value: value) }
                    )
                    .pickerFieldSurface(scale)
                    .frame(idealWidth: 120)
                } label: {
                    // The locator's kind is the row's label, so "Page" is said once.
                    DetailMenu(label: PickerWords.text(.locatorType), names: options.map(\.name),
                               selected: options.firstIndex { $0.term == term } ?? 0,
                               register: { store.locatorMenu = $0 }) { index in
                        if options.indices.contains(index) { store.chooseLocatorKind(item, options[index].term) }
                    }
                    .fixedSize()
                }
                wordsField(PickerWords.text(.before), register: { store.prefixField = $0 }, example: PickerWords.text(.beforeExample), text: Binding(
                    get: { details.prefix ?? "" },
                    set: { store.changeDetails(item, to: details.with(prefix: $0)) }
                ))
                wordsField(PickerWords.text(.after), register: { store.suffixField = $0 }, example: PickerWords.text(.afterExample), text: Binding(
                    get: { details.suffix ?? "" },
                    set: { store.changeDetails(item, to: details.with(suffix: $0)) }
                ))
                let forms = formChoices(details)
                if forms.count > 1 {
                    LabeledContent(PickerWords.text(.showAs)) {
                        DetailMenu(label: PickerWords.text(.showAs), names: forms.map(\.name),
                                   selected: forms.firstIndex { $0.form == (details.form ?? .normal) } ?? 0,
                                   register: { store.formMenu = $0 }) { index in
                            guard forms.indices.contains(index) else { return }
                            let form = forms[index].form
                            store.changeDetails(item, to: details.with(form: form == .normal ? nil : form))
                        }
                    }
                }
            }
            // One box: the popover is the group, so the form draws none of its own.
            .formStyle(.columns)
        }
        .fixedSize(horizontal: false, vertical: true)
        .environment(\.pickerScale, PickerScale(store.textSize))
        .environment(\.backgroundMaterial, .regular)
        .onSubmit { finishEditing(submit: true) }
        .onExitCommand { finishEditing() }
    }

    /// The surface belongs to the field alone, so every field starts at the form's own column.
    private func wordsField(_ name: String, register: @escaping (NSTextField) -> Void, example: String, text: Binding<String>) -> some View {
        LabeledContent(name) {
            NativeTextField(text: text.wrappedValue, placeholder: example, label: name, style: .inset,
                            register: register, command: store.editingInPopover ? fieldCommand : nil,
                            change: { text.wrappedValue = $0 })
                .pickerFieldSurface(scale)
        }
    }

    private func fieldCommand(_ command: Selector) -> Bool {
        if store.editingInPopover, store.panel?.routeCitationCommand(command) == true { return true }
        let submit = command == #selector(NSResponder.insertNewline(_:))
        guard submit || command == #selector(NSResponder.cancelOperation(_:)) else { return false }
        finishEditing(submit: submit)
        return true
    }

    private func finishEditing(submit: Bool = false) {
        // Let AppKit finish the field editor's key event before removing it.
        DispatchQueue.main.async {
            guard store.editingTarget == item else { return }
            if !store.editingInPopover { store.closeCitationDetails() }
            else if submit {
                store.applyCitationDraft()
                store.panel?.submit()
            } else { store.closeEditing() }
        }
    }

    /// Only forms this format writes for this reference, shown with the engine's names.
    private func formChoices(_ details: PickerDetails) -> [PickerForm] {
        let offered = store.state?.forms ?? []
        return (store.catalog?.forms ?? []).filter { option in
            guard offered.contains(option.form) else { return false }
            if option.form == (details.form ?? .normal) { return true }
            let example = store.formExamples.first { $0.form == option.form }
            return example.map { $0.reason == nil && !($0.example ?? "").isEmpty } ?? false
        }
    }
}

/// The engine's rich runs as text: italics, small caps and superscripts kept.
enum CitationText {
    static func styled(_ display: DisplayTree, fallback: String, scale: PickerScale,
                       style: Font.TextStyle = .body, singleLine: Bool = true) -> AttributedString {
        styled(display.nodes.flatMap(\.content), fallback: fallback, scale: scale, style: style, singleLine: singleLine)
    }

    static func styled(_ runs: [DisplayRun], fallback: String = "", scale: PickerScale,
                       style: Font.TextStyle = .body, singleLine: Bool = true) -> AttributedString {
        if runs.isEmpty {
            var text = AttributedString(fallback)
            text[AttributeScopes.SwiftUIAttributes.FontAttribute.self] = scale.font(style)
            return text
        }
        var text = AttributedString()
        for run in runs {
            let shift = run.script == .superscript ? 1 : (run.script == .`subscript` ? -1 : 0)
            var part = AttributedString(singleLine ? run.text.replacingOccurrences(of: "\n", with: " ") : run.text)
            var font = scale.font(shift == 0 ? style : .caption)
            if run.bold == true { font = font.bold() }
            if run.italic == true { font = font.italic() }
            if run.smallCaps == true { font = font.lowercaseSmallCaps() }
            part[AttributeScopes.SwiftUIAttributes.FontAttribute.self] = font
            if shift != 0 {
                part[AttributeScopes.SwiftUIAttributes.BaselineOffsetAttribute.self] = CGFloat(shift * 3)
            }
            if run.underline == true {
                part[AttributeScopes.SwiftUIAttributes.UnderlineStyleAttribute.self] = Text.LineStyle.single
            }
            text += part
        }
        return text
    }
}

// MARK: Helpers

private struct PickerRowFrame: ViewModifier {
    @Environment(\.pickerLayout) private var scale
    let fill: Color
    let compact: Bool

    func body(content: Content) -> some View {
        content
            .padding(.vertical, compact ? scale.tightSpacing : scale.spacing)
            .pickerSurface(.fill(fill))
    }
}

private struct PickerTextColumn: ViewModifier {
    @Environment(\.pickerLayout) private var scale

    func body(content: Content) -> some View {
        content.padding(.leading, scale.titleInset).padding(.trailing, scale.inset)
    }
}

/// An icon and its words on the picker's columns, the icon in its first line's text style.
/// The one line on the picker's columns: a mark in the icon column, the content
/// from the text column, and any trailing controls ending on the action column.
/// Rows, cards, notices, the citation shelf, the search field and the guide's
/// heading are all this line. A line of text aligns on its first baseline, so a
/// symbol in the line's text style centres on its capitals; a row of two lines
/// centres its mark on both.
struct PickerIconLine<Icon: View, Content: View, Trailing: View>: View {
    @Environment(\.pickerLayout) private var scale
    let alignment: VerticalAlignment
    /// How far the content's text sits inside its frame, as a field's does, so
    /// the text and not the frame starts on the text column.
    let textInset: CGFloat
    /// Names the icon and text for the review shots' column measure.
    let name: String?
    let icon: Icon
    let content: Content
    let trailing: Trailing

    init(alignment: VerticalAlignment = .firstTextBaseline, textInset: CGFloat = 0, name: String? = nil,
         @ViewBuilder icon: () -> Icon, @ViewBuilder content: () -> Content,
         @ViewBuilder trailing: () -> Trailing) {
        self.alignment = alignment
        self.textInset = textInset
        self.name = name
        self.icon = icon()
        self.content = content()
        self.trailing = trailing()
    }

    var body: some View {
        let measures = name != nil && ReviewState.requested != nil
        HStack(alignment: alignment, spacing: scale.iconGap - textInset) {
            icon
                .frame(width: scale.iconWidth)
                .anchor(.measure("\(name ?? "").icon"), if: measures)
            content
                .frame(maxWidth: .infinity, alignment: .leading)
                .anchor(.measure("\(name ?? "").text"), if: measures)
            trailing
        }
    }
}

extension PickerIconLine where Trailing == EmptyView {
    init(alignment: VerticalAlignment = .firstTextBaseline, textInset: CGFloat = 0, name: String? = nil,
         @ViewBuilder icon: () -> Icon, @ViewBuilder content: () -> Content) {
        self.init(alignment: alignment, textInset: textInset, name: name, icon: icon, content: content) { EmptyView() }
    }
}

extension PickerIconLine where Icon == PickerSymbol, Trailing == EmptyView {
    /// A symbol in the line's text style, then its words.
    init(symbol: String, name: String = "line", @ViewBuilder content: () -> Content) {
        self.init(name: name, icon: { PickerSymbol(name: symbol) }, content: content)
    }
}

/// A line's symbol: decorative, in the text style around it.
struct PickerSymbol: View {
    let name: String

    var body: some View {
        Image(systemName: name).accessibilityHidden(true)
    }
}

struct AnchorFrames: PreferenceKey {
    static let defaultValue: [PickerStore.Anchor: CGRect] = [:]
    static func reduce(value: inout [PickerStore.Anchor: CGRect], nextValue: () -> [PickerStore.Anchor: CGRect]) {
        value.merge(nextValue()) { $1 }
    }
}

extension View {
    /// Records where a control sits, so its native menu opens at it.
    /// Unrecorded, it adds nothing: no geometry reader waits on the view.
    @ViewBuilder func anchor(_ anchor: PickerStore.Anchor, if recorded: Bool = true) -> some View {
        if recorded {
            background(GeometryReader { geometry in
                Color.clear.preference(key: AnchorFrames.self, value: [anchor: geometry.frame(in: .global)])
            })
        } else {
            self
        }
    }

    /// A row on the picker's columns: its contents run from the icon column's
    /// leading edge to the action column's trailing edge, and its fill sits a
    /// row inset inside the panel, concentric with the panel's corner.
    func pickerRow(fill: Color = .clear, compact: Bool = false) -> some View {
        modifier(PickerRowFrame(fill: fill, compact: compact))
    }

    /// Centres an icon on the capitals of the text beside it, as a symbol centres
    /// on its own. For a stack aligned on its first text baseline.
    func centredOnCaps(of font: NSFont) -> some View {
        alignmentGuide(.firstTextBaseline) { $0[VerticalAlignment.center] + font.capHeight / 2 }
    }

    /// A line without an icon, such as a hint or a heading, on the text column.
    func pickerTextColumn() -> some View {
        modifier(PickerTextColumn())
    }

    /// Records a part for the review shots' column measure; nothing outside a review.
    func measured(_ name: String) -> some View {
        anchor(.measure(name), if: ReviewState.requested != nil)
    }
}

extension Accent {
    func pickerColor(_ contrast: ColorSchemeContrast) -> Color? {
        self == .ibis && contrast != .increased ? .ibisScarlet : nil
    }
}

extension PickerSectionKind {
    /// Rows a search found, where how many there are is news.
    var countsMatches: Bool {
        switch self {
        case .best, .closest, .chosen: true
        case .citedHere, .recentlyAdded, .pasted: false
        }
    }
}
