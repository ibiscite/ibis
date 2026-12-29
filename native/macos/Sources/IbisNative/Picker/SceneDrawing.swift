import SwiftUI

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
/// A line's symbol: decorative, in the text style around it.
struct PickerSymbol: View {
    let name: String

    var body: some View {
        Image(systemName: name).accessibilityHidden(true)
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

private struct PickerRowFrame: ViewModifier {
    @Environment(\.pickerLayout) private var scale
    let fill: Color
    let compact: Bool

    func body(content: Content) -> some View {
        content
            .padding(.vertical, compact ? scale.tightSpacing : scale.spacing)
            .padding(.horizontal, scale.inset).background(fill, in: scale.cardShape)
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

extension View {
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
