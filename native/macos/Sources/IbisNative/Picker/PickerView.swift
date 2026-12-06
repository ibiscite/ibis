import AppKit
import SwiftUI

// The picker's content: one field, one list, one footer, laid out with
// the system's own controls. Every size is a multiple of the picker's scale.

/// The picker's one grid, as in Spotlight. The search glyph, each row's kind
/// symbol and the status symbol share the icon column; the query, hints,
/// titles and bylines start on `title`; headings and the footer on `edge`.
///
///     | rowInset |  …  | icon | 10 | title …
///     ^ window   ^ selection  ^ edge   ^ title
struct PickerGrid {
    let s: CGFloat
    var width: CGFloat { 640 * s }
    /// Where icons, section headings and the footer start.
    var edge: CGFloat { 18 * s }
    /// The icon column's width.
    var icon: CGFloat { 30 * s }
    /// Where the query, hints, titles and bylines start.
    var title: CGFloat { edge + icon + 10 * s }
    /// The selection fill's outer margin.
    var rowInset: CGFloat { 8 * s }
    var trailing: CGFloat { 16 * s }
    /// The query's font size.
    var query: CGFloat { fieldFont(.query).pointSize }
    /// How far the query's x-height middle sits below its line's centre.
    var queryXHeightDrop: CGFloat {
        let font = fieldFont(.query)
        return (font.ascender + font.descender) / 2 - font.xHeight / 2
    }
    var header: CGFloat { 56 * s }
    var hint: CGFloat { 22 * s }
    var highlightCard: CGFloat { 72 * s }
    var heading: CGFloat { 26 * s }
    var resultsInset: CGFloat { 6 * s }
    var footer: CGFloat { 44 * s }
    var status: CGFloat { 30 * s }
    /// Room for an empty state's symbol, two lines and a button, at any text size.
    var empty: CGFloat { 170 + 50 * s }
    func row(_ density: Density) -> CGFloat { (density == .compact ? 44 : 52) * s }
}

struct PickerView: View {
    @ObservedObject var store: PickerStore
    @FocusState private var focusedControl: PickerControl?

    var body: some View {
        let grid = PickerGrid(s: store.scale)
        GeometryReader { geometry in
            let layout = store.resultsLayout(in: geometry.size, grid: grid)
            VStack(spacing: 0) {
                SearchHeader(store: store, grid: grid)
                if let readsAs = store.readsAs {
                    Text(readsAs)
                        .pickerText(.quiet, grid)
                        .lineLimit(1)
                        .padding(.leading, grid.title)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .frame(height: grid.hint, alignment: .top)
                        .accessibilityLabel(readsAs)
                }
                if let highlight = store.highlightCard {
                    highlightCard(highlight, grid: grid)
                }
                if let empty = store.screen?.empty {
                    let height = store.emptyViewport(in: geometry.size, grid: grid)
                    Divider().frame(height: 1)
                    EmptyStateView(state: empty, store: store, grid: grid, compact: height < grid.empty)
                        .frame(height: height)
                        .anchor(.results)
                } else if store.showsList {
                    Divider().frame(height: 1)
                    ResultsList(store: store, grid: grid, layout: layout)
                        .frame(height: layout.viewport.height)
                        .anchor(.results)
                } else {
                    Spacer(minLength: 0)
                }
                if let notice = store.engineNotice {
                    PickerNoticeLine(text: notice.text, kind: notice.kind, notice: notice, store: store, grid: grid,
                                     width: geometry.size.width, focus: $focusedControl)
                        .id(InlineNoticeIdentity(opening: notice.opening, prompt: notice.prompt))
                        .onAppear { store.noticeShown(notice) }
                        .task(id: notice.text) {
                            guard notice.kind == .remark else { return }
                            try? await Task.sleep(for: .seconds(8))
                            if !Task.isCancelled { store.updateNoticeContext() }
                        }
                        .anchor(.status)
                } else if let problem = store.clientProblem {
                    PickerNoticeLine(text: problem, kind: .problem, store: store, grid: grid,
                                     width: geometry.size.width, focus: $focusedControl).anchor(.status)
                }
                if store.practicing {
                    Divider().frame(height: 1)
                    PickerPracticeLine(store: store, grid: grid)
                } else if store.showsFooter {
                    Divider().frame(height: 1)
                    Footer(store: store, grid: grid, focus: $focusedControl)
                    if let warnings = store.citationWarnings {
                        Text(warnings)
                            .pickerText(.quiet, grid)
                            .lineLimit(2)
                            .padding(.horizontal, grid.edge)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .frame(height: grid.status, alignment: .topLeading)
                            .help(warnings)
                            .accessibilityLabel(warnings)
                    }
                }
            }
            .onPreferenceChange(AnchorFrames.self) { store.anchors = $0 }
        }
        .onAppear { store.panel?.keyboardFocus = $focusedControl }
        .onDisappear { store.panel?.keyboardFocus = nil }
        .task(id: store.waitsForHighlight) { @MainActor in
            while store.waitsForHighlight && !Task.isCancelled {
                do { try await Task.sleep(for: .milliseconds(100)) } catch { break }
                store.pollHighlight()
            }
        }
        .onChange(of: focusedControl) { previous, next in
            store.keyboardFocusMoved(from: previous, to: next)
            guard previous != nil, next == nil else { return }
            // SwiftUI can also clear the binding as the control leaves.
            // Let any new focus settle before returning to the AppKit field.
            Task { @MainActor in
                if focusedControl == nil { store.restoreSearchFocus() }
            }
        }
    }

    private func highlightCard(_ highlight: PickerHighlight, grid: PickerGrid) -> some View {
        VStack(alignment: .leading, spacing: 4 * grid.s) {
            Text(highlight.excerpt)
                .pickerText(.quiet, grid)
                .foregroundStyle(.secondary)
                .lineLimit(2)
                .frame(maxWidth: .infinity, alignment: .leading)
            HStack {
                Text([highlight.page, highlight.citation].compactMap { $0 }.joined(separator: " · "))
                    .pickerText(.quiet, grid)
                    .lineLimit(1)
                Spacer(minLength: 8 * grid.s)
                Button(highlight.actionLabel) { store.send(.citeHighlight) }
                    .controlSize(.small)
            }
        }
        .padding(.horizontal, grid.edge)
        .frame(height: grid.highlightCard)
        .background(Color.secondary.opacity(0.08))
    }
}

private struct InlineNoticeIdentity: Hashable {
    let opening: UInt64
    let prompt: NoticePrompt?
}

// MARK: Search

private struct SearchHeader: View {
    @ObservedObject var store: PickerStore
    let grid: PickerGrid

    private var drag: some Gesture {
        WindowDragGesture().onEnded { _ in store.panel?.rememberPosition() }
    }

    var body: some View {
        let label = PickerWords.text(.search)
        let placeholder = store.screen.map { $0.searchPrompt ?? "" } ?? label
        HStack(spacing: 0) {
            SearchFieldGlyph(grid: grid, icon: store.searchIcon)
                .contentShape(Rectangle())
                .gesture(drag)
                .simultaneousGesture(LongPressGesture().onEnded { _ in store.panel?.resetPosition() })
                .allowsWindowActivationEvents()
                .anchor(.glyph)
                .padding(.trailing, grid.title - grid.edge - grid.icon)
            NativeTextField(
                text: store.query,
                selectAllOnChange: store.selectionSeed,
                placeholder: placeholder,
                label: label,
                style: .plain,
                font: grid.fieldFont(.query),
                textColor: grid.fieldColor(.query),
                placeholderColor: grid.fieldColor(.quiet),
                register: { store.searchField = $0 },
                change: { store.searchInput($0) }
            )
            .anchor(.query)
            if store.isOpening {
                ProgressView().controlSize(.small)
            }
        }
        .padding(.leading, grid.edge)
        .padding(.trailing, grid.trailing)
        .frame(height: grid.header)
        .background {
            Color.clear.contentShape(Rectangle())
                .gesture(drag)
                .allowsWindowActivationEvents()
        }
    }
}

/// The search field's colour bird in the icon column, centred above the rows' symbols.
struct SearchFieldGlyph: View {
    let grid: PickerGrid
    var icon: SearchIcon = .bird
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        Group {
            if icon == .magnifier {
                Image(systemName: "magnifyingglass").font(.system(size: grid.query))
            } else if icon == .bird, let image = PickerArt.image(scheme == .dark ? "pickerMark-dark" : "pickerMark") {
                Image(nsImage: image).resizable().interpolation(.high).aspectRatio(contentMode: .fit)
                    .frame(height: 28 * grid.s)
            }
        }
        .frame(width: grid.icon)
        // Sized to the query, and centred on its x-height rather than its line box.
        .offset(y: grid.queryXHeightDrop)
        .accessibilityHidden(true)
    }
}

/// The brand's drawings bundled for the picker, by file name.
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

    static func image(_ name: String) -> NSImage? { images[name] }
}

// MARK: Results

private struct ResultsList: View {
    @ObservedObject var store: PickerStore
    let grid: PickerGrid
    let layout: PickerResultsLayout
    @State private var position = ScrollPosition()

    var body: some View {
        ScrollView(.vertical) {
            // The engine bounds the results. A regular stack gives the scroll
            // view exact offsets even when headings and rows differ in height.
            VStack(alignment: .leading, spacing: 0) {
                ForEach(store.sections, id: \.kind) { section in
                    SectionHeading(title: store.inPalette ? PickerWords.text(.actionsTitle) : section.kind.label, grid: grid)
                    ForEach(section.rows, id: \.id) { row in
                        resultRow(row)
                    }
                }
            }
            .padding(.vertical, grid.resultsInset)
        }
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
        .accessibilityLabel(PickerWords.text(store.inPalette ? .actionsTitle : .references))
    }

    @ViewBuilder private func resultRow(_ row: PickerRow) -> some View {
        let highlighted = row.id == store.highlight
        let added = store.isAdded(row.id)
        let referenceActions = !store.practicing && !store.inPalette
        let view = ResultRow(row: row, highlighted: highlighted, emphasized: highlighted && store.isKey,
                         added: added, note: store.entry(row.id)?.note,
                         number: store.numbers && !store.inPalette ? layout.number(for: row.id) : nil,
                         density: store.density, grid: grid, showItemType: store.showItemType, accentColor: store.accent.pickerColor, marksColumns: row.id == store.rows.first?.id,
                         actions: referenceActions ? RowActions(toggle: {
                                if !added { store.reportButton(.toggle) }
                                store.toggle(row.id)
                            }, peek: { store.togglePeek(row.id) }) : RowActions())
            .onTapGesture { click(row) }
            .accessibilityAction {
                if !store.runPalette(row: row.id) { click(row) }
            }
            .contextMenu { if referenceActions { rowMenu(row, added: added) } }
        if highlighted, ReviewState.requested == .larger {
            view.anchor(.selectedRow)
        } else {
            view
        }
    }

    @ViewBuilder private func rowMenu(_ row: PickerRow, added: Bool) -> some View {
        Button(PickerWords.text(added ? .remove : .add)) { store.toggle(row.id) }
        if added { Button(PickerWords.text(.editPage)) { store.edit(row.id) } }
        Button(PickerWords.text(.peek)) { store.togglePeek(row.id) }
    }

    private func click(_ row: PickerRow) {
        let event = NSApp.currentEvent
        if store.inPalette {
            if (event?.clickCount ?? 1) >= 2 { _ = store.runPalette(row: row.id) }
            else { store.highlight(row.id) }
        } else if !store.practicing, event?.modifierFlags.contains(.command) == true {
            store.toggle(row.id)
        } else if store.doubleClickSends, (event?.clickCount ?? 1) >= 2, row.id == store.highlight {
            store.deliver()
            return
        } else {
            store.highlight(row.id)
        }
        store.focusSearch()
    }
}

private struct SectionHeading: View {
    let title: String
    let grid: PickerGrid

    var body: some View {
        Text(title)
            .pickerText(.heading, grid)
            .padding(.leading, grid.edge)
            .padding(.bottom, 4 * grid.s)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
            .frame(height: grid.heading)
            .accessibilityAddTraits(.isHeader)
    }
}

struct RowActions {
    var toggle: (() -> Void)?
    var peek: (() -> Void)?
}

/// Two lines: the title and its actions, then the byline and trailing date.
/// A reference in the citation carries a check in the icon column.
struct ResultRow: View {
    let row: PickerRow
    let highlighted: Bool
    let emphasized: Bool
    let added: Bool
    let note: String?
    let number: Int?
    let density: Density
    let grid: PickerGrid
    var showItemType = true
    var accentColor: Color?
    /// The first row records where its icon and title sit, so review shots can check the grid.
    var marksColumns = false
    var actions = RowActions()
    @State private var hovered = false

    // Each piece has its own type, so the compiler checks the row quickly.
    private var ink: Color { grid.textColor(.body, selected: emphasized) }
    private var accent: Color { emphasized ? ink : (accentColor ?? Color.accentColor) }

    var body: some View {
        HStack(spacing: 0) {
            icon
            lines
        }
        .padding(.leading, grid.edge - grid.rowInset)
        .padding(.trailing, 12 * grid.s)
        .frame(height: grid.row(density))
        .background(RoundedRectangle(cornerRadius: 10 * grid.s, style: .continuous).fill(fill))
        .padding(.horizontal, grid.rowInset)
        .contentShape(Rectangle())
        .onHover { hovered = $0 }
        .help(tooltip)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(spokenLabel)
        .accessibilityHint(number.map { "⌘\($0)" } ?? "")
        .accessibilityAddTraits(highlighted ? [.isSelected, .isButton] : .isButton)
        .accessibilityActions { accessibilityButtons }
    }

    /// The icon column: a number while ⌘ is held, a check once added, else the kind.
    @ViewBuilder private var symbol: some View {
        if let number {
            Text(verbatim: "\(number)").monospacedDigit().pickerText(.key, grid, selected: emphasized)
        } else if added {
            Image(systemName: "checkmark.circle.fill").pickerSymbol(.added, grid).foregroundStyle(accent)
        } else if showItemType {
            Image(systemName: row.kind.symbol).pickerSymbol(.kind, grid).foregroundStyle(grid.textColor(.quiet, selected: emphasized))
        }
    }

    private var icon: some View {
        symbol
            .frame(width: grid.icon)
            .anchor(.rowIcon, if: marksColumns)
            .padding(.trailing, grid.title - grid.edge - grid.icon)
    }

    private var lines: some View {
        VStack(alignment: .leading, spacing: (density == .compact ? 1 : 3) * grid.s) {
            titleLine(hovered: hovered)
            HStack(alignment: .firstTextBaseline, spacing: 12 * grid.s) {
                RowByline(options: bylines, note: note, matchReasons: row.matchReasons)
                    .frame(maxWidth: .infinity, alignment: .leading)
                if let date = row.dateText {
                    Text(date)
                        .lineLimit(1)
                        .monospacedDigit()
                        .fixedSize(horizontal: true, vertical: false)
                        .layoutPriority(1)
                }
            }
            .pickerText(.quiet, grid, selected: emphasized)
        }
    }

    func titleLine(hovered: Bool) -> some View {
        let actionCount = (actions.toggle == nil ? 0 : 1) + (actions.peek == nil ? 0 : 1)
        let actionWidth = CGFloat(actionCount) * HoverButton.width(grid) + CGFloat(max(0, actionCount - 1)) * actionGap
        // The buttons keep their own room beside the title, so they never cover its words and
        // the title does not move when they appear. The tooltip holds the whole title.
        return HStack(spacing: actionGap) {
            Text(row.title)
                .pickerText(.title, grid, selected: emphasized)
                .lineLimit(1)
                .truncationMode(.tail)
                .anchor(.rowTitle, if: marksColumns)
                .frame(maxWidth: .infinity, alignment: .leading)
            if hovered, actionCount > 0 {
                hoverButtons.fixedSize()
            } else if actionCount > 0 {
                Color.clear.frame(width: actionWidth, height: 1)
            }
        }
        .frame(height: 18 * grid.s)
    }

    private var actionGap: CGFloat { 6 * grid.s }

    private var hoverButtons: some View {
        HStack(spacing: actionGap) {
            if let toggle = actions.toggle {
                HoverButton(symbol: added ? "minus" : "plus", label: added ? .remove : .add, ink: ink,
                            grid: grid, perform: toggle)
            }
            if let peek = actions.peek { HoverButton(symbol: "eye", label: .peek, ink: ink, grid: grid, perform: peek) }
        }
    }

    @ViewBuilder private var accessibilityButtons: some View {
        if let toggle = actions.toggle { Button(PickerWords.text(added ? .remove : .add), action: toggle) }
        if let peek = actions.peek { Button(PickerWords.text(.peek), action: peek) }
    }

    private var tooltip: String {
        let parts: [String] = [row.title, row.fullByline] + row.matchReasons + [row.citationKey ?? ""]
        return parts.filter { !$0.isEmpty }.joined(separator: "\n")
    }

    private var bylineKind: String? {
        switch row.itemType {
        case "dataset", "software": row.kindLabel
        default: nil
        }
    }

    private var bylines: [String] {
        guard let bylineKind else { return row.bylines }
        if row.bylines.isEmpty { return [bylineKind] }
        return row.bylines.map { "\($0) · \(bylineKind)" }
    }

    var spokenLabel: String {
        var parts = [row.title] + row.authors
        parts += [row.journal, bylineKind, note].compactMap { $0 }
        parts += row.matchReasons
        if let date = row.dateText { parts.append(date) }
        if added { parts.append(PickerWords.text(.cited)) }
        if bylineKind == nil { parts.append(row.kindLabel) }
        if let key = row.citationKey { parts.append(key) }
        return parts.filter { !$0.isEmpty }.joined(separator: ", ")
    }

    private var fill: Color {
        if emphasized { return PickerGrid.selectionFill }
        if highlighted { return Color(nsColor: .unemphasizedSelectedContentBackgroundColor) }
        return hovered ? Color.primary.opacity(0.06) : .clear
    }
}

/// The people, venue, locator and match reason can share the room left by the date.
struct RowByline: View {
    let options: [String]
    let note: String?
    let matchReasons: [String]
    @Environment(\.layoutDirection) private var direction

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 0) {
            Byline(options: options)
            if let note {
                Text(verbatim: Self.line([note], after: options.isEmpty ? "" : " · ", direction))
                    .lineLimit(1)
            }
            if !matchReasons.isEmpty {
                Text(verbatim: Self.line(matchReasons, after: "  ", direction)).italic().lineLimit(1)
            }
        }
    }

    /// `parts` joined by " · " after `lead`. A direction mark sets the line in the layout's
    /// direction and each part is isolated, so the separators stay between the parts in either
    /// direction, whatever script each part is in.
    static func line(_ parts: [String], after lead: String, _ direction: LayoutDirection) -> String {
        let mark = direction == .rightToLeft ? "\u{200F}" : "\u{200E}"
        return mark + lead + parts.map { "\u{2068}\($0)\u{2069}" }.joined(separator: " · ")
    }
}

private struct HoverButton: View {
    let symbol: String
    let label: PickerWord
    let ink: Color
    let grid: PickerGrid
    let perform: () -> Void

    static func width(_ grid: PickerGrid) -> CGFloat { 24 * grid.s }

    var body: some View {
        Button(action: perform) {
            Image(systemName: symbol)
                .pickerSymbol(.rowAction, grid)
                .foregroundStyle(ink)
                .frame(width: Self.width(grid), height: Self.width(grid))
                .background(Circle().fill(Color.primary.opacity(0.08)))
        }
        .buttonStyle(.plain)
        .help(PickerWords.text(label))
        .accessibilityLabel(PickerWords.text(label))
    }
}

/// The engine sends bylines longest first; show the first one that fits whole.
private struct Byline: View {
    let options: [String]

    var body: some View {
        ViewThatFits(in: .horizontal) {
            ForEach(options, id: \.self) { Text($0).lineLimit(1).fixedSize() }
            Text(options.last ?? "").lineLimit(1)
        }
    }
}

extension PickerRowKind {
    var symbol: String {
        switch self {
        case .article: "doc.text"
        case .book: "book.closed"
        case .chapter: "text.book.closed"
        case .thesis: "graduationcap"
        case .web: "globe"
        case .report: "doc.richtext"
        case .other: "doc"
        }
    }
}

extension PickerSectionKind {
    var label: String {
        let word: PickerWord = switch self {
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
    let state: PickerEmpty
    let store: PickerStore
    let grid: PickerGrid
    let compact: Bool

    var body: some View {
        Group {
            if state.kind == .noMatches || compact {
                VStack(spacing: 3 * grid.s) {
                    Text(state.title).pickerText(.panelTitle, grid)
                    if let detail = state.detail { Text(detail).pickerText(.quiet, grid) }
                    HStack(spacing: 12 * grid.s) { actions }
                        .pickerText(.body, grid)
                }
                .multilineTextAlignment(.center)
                .padding(.horizontal, grid.edge)
            } else {
                card
            }
        }
        // A library file dragged from Finder opens as the chooser would open it.
        .onDrop(of: [.fileURL], isTargeted: nil) { providers in
            guard state.kind == .choose || state.kind == .practiceOffer, let provider = providers.first else { return false }
            _ = provider.loadObject(ofClass: URL.self) { url, _ in
                guard let url else { return }
                DispatchQueue.main.async { _ = store.dropLibrary(url.standardizedFileURL) }
            }
            return true
        }
    }

    private var card: some View {
        ContentUnavailableView {
            if let symbol {
                Label(state.title, systemImage: symbol).pickerText(.panelTitle, grid)
            } else {
                Text(state.title).pickerText(.panelTitle, grid)
            }
        } description: {
            if let detail = state.detail { Text(detail).pickerText(.quiet, grid) }
        } actions: {
            actions.pickerText(.body, grid)
        }
        .controlSize(grid.s >= 1.4 ? .large : .regular)
    }

    @ViewBuilder private var actions: some View {
        if let primary = state.primary {
            PickerTextAction(primary.label, grid: grid, style: store.isKey ? .prominent : .bordered) {
                store.run(primary.id)
            }
            .disabled(!primary.enabled)
        }
        if let secondary = state.secondary {
            PickerTextAction(secondary.label, grid: grid) { store.run(secondary.id) }
                .disabled(!secondary.enabled)
        }
    }

    private var symbol: String? {
        switch state.kind {
        case .newLibrary, .choose: "books.vertical"
        case .practiceOffer: "quote.bubble"
        case .missing: "questionmark.folder"
        case .unreadable: "exclamationmark.triangle"
        case .noMatches, .practiceSearch: nil
        }
    }
}

// MARK: Footer

/// Format, citation preview, the main delivery action and Actions.
private struct Footer: View {
    @ObservedObject var store: PickerStore
    let grid: PickerGrid
    let focus: FocusState<PickerControl?>.Binding

    private var formatName: String { store.screen?.formatName ?? "" }

    private func canHoldFocus(_ control: PickerControl) -> Bool {
        store.canHoldFocus(control, focused: focus.wrappedValue)
    }

    var body: some View {
        HStack(spacing: 12 * grid.s) {
            PickerTextAction(formatName, grid: grid, style: .menu, perform: store.openFormatMenu)
                .disabled(!store.canRun(.format))
                .pickerKeyboardFocus(enabled: canHoldFocus(.format),
                                     activate: store.openFormatMenu)
                .focused(focus, equals: .format)
                .frame(maxWidth: 140 * grid.s)
                .fixedSize()
                .help(store.screen?.formatContext ?? formatName)
                .accessibilityLabel(store.screen?.formatAccessibilityLabel ?? formatName)
                .accessibilityHint(store.screen?.formatContext ?? "")
                .anchor(.format)
                .popover(isPresented: Binding(
                    get: { store.explainingFormat != nil },
                    set: { if !$0 { store.closeWhyFormat() } }
                ), arrowEdge: .bottom) {
                    if let explanation = store.explainingFormat {
                        WhyFormatPopover(explanation: explanation, title: store.title(.whyFormat), grid: grid,
                                         useOnce: { id in
                                             store.closeWhyFormat()
                                             store.useFormatOnce(id)
                                         }, makeDefault: { request in
                                             store.closeWhyFormat()
                                             store.changeFormat(request)
                                         })
                    }
                }

            CitationPreview(store: store, grid: grid, focus: focus)
                .frame(maxWidth: .infinity, alignment: .leading)
                .anchor(.citation)
                .popover(isPresented: Binding(
                    get: { store.editing != nil },
                    set: { if !$0 { store.editingClosed() } }
                ), arrowEdge: .bottom) {
                    if let item = store.editing { DetailsPopover(store: store, item: item) }
                }

            // The full title, or one word when Larger Text leaves no room: never clipped.
            ViewThatFits(in: .horizontal) {
                deliveryButton(store.deliveryTitle)
                deliveryButton(store.deliveryShortTitle)
            }
            .pickerKeyboardFocus(enabled: canHoldFocus(.delivery),
                                 activate: deliver)
            .focused(focus, equals: .delivery)
            .layoutPriority(1)
            .anchor(.delivery)

            PickerTextAction(PickerWords.text(.actionsTitle), grid: grid, style: .command,
                             perform: {
                                 store.reportButton(.actions)
                                 store.openActionsMenu()
                             })
            .disabled(store.isOpening)
            .pickerKeyboardFocus(activate: store.openActionsMenu)
            .fixedSize()
            .focused(focus, equals: .actions)
            .help([PickerWords.text(.actionsTitle), store.key(for: .actions)?.glyph].compactMap { $0 }.joined(separator: "  "))
            .accessibilityLabel(PickerWords.text(.actionsTitle))
            .anchor(.actions)
        }
        .pickerText(.body, grid)
        .padding(.leading, grid.edge)
        .padding(.trailing, grid.trailing)
        .frame(height: grid.footer)
    }

    private func deliver() {
        guard !store.isOpening else { return }
        store.deliver(copyOnly: store.optionHeld)
    }

    private func deliveryButton(_ title: String) -> some View {
        PickerTextAction(title, grid: grid, style: .prominent, icon: store.destinationIcon, perform: deliver)
        .fixedSize()
        .help([store.deliveryTitle, store.deliveryKey].compactMap { $0 }.joined(separator: "  "))
        .disabled(!store.canRun(store.optionHeld ? .copy : .deliver))
        .accessibilityLabel(store.deliveryTitle)
        .accessibilityHint(store.action(store.optionHeld ? .copy : .deliver)?.refusal?.text ?? PickerWords.text(.returnKey))
    }
}

/// The citation exactly as Return delivers it. The match not yet added is
/// drawn quieter. With several added references a count opens their menu:
/// page, order and removal live there, not in a tray.
private struct CitationPreview: View {
    @ObservedObject var store: PickerStore
    let grid: PickerGrid
    let focus: FocusState<PickerControl?>.Binding

    var body: some View {
        let added = store.added
        HStack(spacing: 8 * grid.s) {
            if store.canHoldFocus(.citation, focused: focus.wrappedValue), let preview = store.state?.preview {
                let provisional = Set(store.citation.indices.filter { !store.citation[$0].added })
                Button(action: store.citationClicked) {
                    Text(CitationText.styled(preview.display, fallback: preview.text, grid: grid,
                                             quiet: provisional))
                        .pickerText(.citation, grid)
                        .lineLimit(2, reservesSpace: true)
                }
                .buttonStyle(.plain)
                .pickerKeyboardFocus(activate: store.citationClicked)
                .focused(focus, equals: .citation)
                .help(preview.text)
                .accessibilityLabel(PickerWords.text(.token, preview.text))
            }
            if store.canHoldFocus(.references, focused: focus.wrappedValue) {
                PickerTextAction(PickerWords.text(.referenceCount, added.count.formatted()), grid: grid, style: .menu,
                                 perform: store.openCitationMenu)
                .pickerKeyboardFocus()
                .focused(focus, equals: .references)
                .fixedSize()
            }
        }
    }
}

/// The page, the words before and after, and the form of one reference.
private struct DetailsPopover: View {
    @ObservedObject var store: PickerStore
    let item: ItemRef

    var body: some View {
        let grid = PickerGrid(s: store.scale)
        let entry = store.entry(item)
        let details = store.details(for: item)
        let options = store.catalog?.locators ?? []
        let term = store.locatorKind(for: item)
        let name = options.first { $0.term == term }?.name ?? PickerWords.text(.page)
        VStack(alignment: .leading, spacing: 10 * grid.s) {
        if let title = entry?.row.title {
            Text(title).pickerText(.panelTitle, grid).lineLimit(2).fixedSize(horizontal: false, vertical: true)
        }
        Form {
            LabeledContent {
                NativeTextField(
                    text: details.locator?.value ?? "", placeholder: "", label: name, style: .rounded,
                    font: grid.fieldFont(.body),
                    textColor: grid.fieldColor(.body),
                    register: { store.locatorField = $0 },
                    clicked: { store.reportInput(.page, mouse: true) },
                    change: { value in store.changeLocator(item, value: value) }
                )
                .frame(width: 120 * grid.s)
            } label: {
                // The locator's kind is the row's label, so "Page" is said once.
                Picker(PickerWords.text(.locatorType), selection: Binding(
                    get: { term },
                    set: { next in store.chooseLocatorKind(item, next) }
                )) {
                    ForEach(options, id: \.term) { Text($0.name).tag($0.term) }
                }
                .labelsHidden()
                // A borderless pop-up reads as the label column's own text.
                .pickerStyle(.menu)
                .buttonStyle(.borderless)
                .fixedSize()
            }
            TextField(PickerWords.text(.before), text: Binding(
                get: { details.prefix ?? "" },
                set: { store.changeDetails(item, to: details.with(prefix: $0)) }
            ), prompt: prompt(.beforeExample, grid: grid))
            TextField(PickerWords.text(.after), text: Binding(
                get: { details.suffix ?? "" },
                set: { store.changeDetails(item, to: details.with(suffix: $0)) }
            ), prompt: prompt(.afterExample, grid: grid))
            let forms = formChoices(details)
            if forms.count > 1 {
                Picker(PickerWords.text(.showAs), selection: Binding(
                    get: { details.form ?? .normal },
                    set: { store.changeDetails(item, to: details.with(form: $0 == .normal ? nil : $0)) }
                )) {
                    ForEach(forms, id: \.form) { option in Text(option.name).tag(option.form) }
                }
                .buttonStyle(.borderless)
            }
        }
        // One box: the popover is the group, so the form draws none of its own.
        .formStyle(.columns)
        .pickerText(.body, grid)
        }
        .padding(16 * grid.s)
        .frame(width: 340 * grid.s)
        .fixedSize(horizontal: false, vertical: true)
        .onSubmit { store.closeEditing() }
    }

    private func prompt(_ word: PickerWord, grid: PickerGrid) -> Text {
        Text(PickerWords.text(word)).font(grid.textFont(.quiet)).foregroundColor(grid.textColor(.quiet))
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
    /// Runs owned by a pending entry take the quiet colour.
    static func styled(_ display: DisplayTree, fallback: String, grid: PickerGrid,
                       quiet: Set<Int> = [], singleLine: Bool = true) -> AttributedString {
        let runs = display.nodes.flatMap { node in node.content.map { (run: $0, item: node.item.map(Int.init)) } }
        guard !runs.isEmpty else { return AttributedString(fallback) }
        var text = AttributedString()
        for (run, item) in runs {
            let shift = run.script == .superscript ? 1 : (run.script == .`subscript` ? -1 : 0)
            var part = AttributedString(singleLine ? run.text.replacingOccurrences(of: "\n", with: " ") : run.text)
            var font = grid.textFont(shift == 0 ? .citation : .citationScript, bold: run.bold == true)
            if run.italic == true { font = font.italic() }
            if run.smallCaps == true { font = font.lowercaseSmallCaps() }
            part[AttributeScopes.SwiftUIAttributes.FontAttribute.self] = font
            if shift != 0 {
                part[AttributeScopes.SwiftUIAttributes.BaselineOffsetAttribute.self] = CGFloat(shift * 3) * grid.s
            }
            if run.underline == true {
                part[AttributeScopes.SwiftUIAttributes.UnderlineStyleAttribute.self] = Text.LineStyle.single
            }
            if let item, quiet.contains(item) {
                part[AttributeScopes.SwiftUIAttributes.ForegroundColorAttribute.self] = grid.textColor(.quiet)
            }
            text += part
        }
        return text
    }
}

// MARK: Helpers

struct AnchorFrames: PreferenceKey {
    static let defaultValue: [PickerStore.Anchor: CGRect] = [:]
    static func reduce(value: inout [PickerStore.Anchor: CGRect], nextValue: () -> [PickerStore.Anchor: CGRect]) {
        value.merge(nextValue()) { $1 }
    }
}

private extension View {
    /// Records where a control sits, so its native menu opens at it.
    func anchor(_ anchor: PickerStore.Anchor, if recorded: Bool = true) -> some View {
        background(GeometryReader { geometry in
            Color.clear.preference(key: AnchorFrames.self, value: recorded ? [anchor: geometry.frame(in: .global)] : [:])
        })
    }
}

extension Accent {
    var pickerColor: Color? {
        self == .ibis ? Color(red: 194 / 255, green: 58 / 255, blue: 28 / 255) : nil
    }
}
