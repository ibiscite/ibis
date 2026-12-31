import SwiftUI

struct RowButton: View {
    let symbol: String
    let title: String
    let key: PickerKeyChord?
    let perform: () -> Void

    init(symbol: String, label: PickerWord, perform: @escaping () -> Void) {
        self.init(symbol: symbol, title: PickerWords.text(label), perform: perform)
    }

    init(symbol: String, title: String, key: PickerKeyChord? = nil, perform: @escaping () -> Void) {
        self.symbol = symbol
        self.title = title
        self.key = key
        self.perform = perform
    }

    var body: some View {
        Button(action: perform) {
            Image(systemName: symbol).macTextStyle(.body).fontWeight(.medium)
                .frame(width: DesignTokens.target, height: DesignTokens.target)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help([title, PickerActionKey(key)?.glyph].compactMap { $0 }.joined(separator: "  "))
        .accessibilityLabel([title, key?.words].compactMap { $0 }.joined(separator: ", "))
    }
}

struct RowActions: View {
    let scene: PickerScene
    let place: PickerRowMenuPlace
    let driver: SceneDriver
    let index: UInt64

    var body: some View {
        HStack(spacing: DesignTokens.gapTight) {
            if let file = place.dragFile {
                Image(systemName: "paperclip")
                    .frame(width: DesignTokens.target, height: DesignTokens.target)
                    .contentShape(Rectangle())
                    .help(file).accessibilityLabel(file)
                    .onDrag { driver.citationDrag(scene, row: index, file: true) }
            }
            ForEach(place.inline, id: \.self) { id in
                if let spec = scene.buttons.first(where: { $0.id == id }) {
                    let toggle = id == place.toggle
                    let symbol = toggle ? (id.hasPrefix("take-row:") ? "minus" : "plus") : "eye"
                    let command = toggle ? "add" : "cmd-Peek"
                    let key = spec.keys.first ?? scene.buttons.first { $0.id == command }?.keys.first
                    RowButton(symbol: symbol, title: spec.label, key: key) {
                        driver.click(id, in: scene, on: .row(row: index))
                    }.disabled(spec.off != nil)
                }
            }
        }.fixedSize()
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
struct ResultRow: View {
    @Environment(\.pickerLayout) private var scale
    let row: PickerRow
    let highlighted: Bool
    let emphasized: Bool
    let added: Bool
    let note: String?
    var size = Density.medium
    var showItemType = true
    /// The first row records where its icon and title sit for the gallery.
    var marksColumns = false
    var number: String?
    var actions: RowActions?
    var tap: ((Bool) -> Void)?
    @State private var hovered = false
    @FocusState private var focused: Bool
    @AccessibilityFocusState private var spokenFocus: Bool

    var body: some View {
        HStack(spacing: scale.iconGap) {
            HStack(spacing: scale.iconGap) {
                icon
                lines.frame(maxWidth: .infinity, alignment: .leading)
            }
            .contentShape(Rectangle())
            .help(tooltip)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(spokenLabel)
            .accessibilityFocused($spokenFocus)
            .accessibilityAddTraits(highlighted ? [.isSelected, .isButton] : .isButton)
            .onTapGesture(count: 2) { tap?(true) }
            .onTapGesture { tap?(false) }
            if let actions {
                let shown = highlighted || hovered || spokenFocus || focused
                actions.foregroundStyle(MacLayout.selectionInk(emphasized))
                    .focused($focused)
                    .opacity(shown ? 1 : 0)
                    .allowsHitTesting(shown)
            }
        }
        .padding(.vertical, size == .small ? scale.tightSpacing : scale.spacing)
        .padding(.horizontal, scale.rowPadding)
        .background(fill, in: scale.cardShape)
        .contentShape(Rectangle())
        .onHover { hovered = $0 }
    }

    private var icon: some View {
        Group {
            if let number {
                PickerKeycap(glyph: number)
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

extension View {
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
