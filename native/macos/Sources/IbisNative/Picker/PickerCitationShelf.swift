import SwiftUI

/// A one-line result at rest, with the full output and reference edits one click away.
struct PickerCitationShelf: View {
    @ObservedObject var store: PickerStore
    let focus: FocusState<PickerControl?>.Binding
    @Environment(\.colorScheme) private var scheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    @Environment(\.pickerLayout) private var scale
    @State private var hovered = false

    private var preview: PickerPreviewResult? { store.screen?.preview }
    private var title: String { PickerWords.text(.details) }

    var body: some View {
        // The button fills the card, so the whole card takes the click: its content insets itself.
        button
            .pickerCard(interactive: !reduceMotion && store.canOpenCitationDetails)
            .onHover { hovered = $0 }
            .anchor(.citation)
            .padding(.horizontal, scale.rowInset)
    }

    private func toggleDetails() {
        if store.citationDetailsOpen { store.closeCitationDetails() } else { store.openCitationDetails() }
    }

    private var button: some View {
        Button(action: toggleDetails) {
            // The beak in the icon column, the citation on the text column, the disclosure in the action column.
            PickerIconLine {
                beak.centredOnCaps(of: citationFont)
            } content: {
                HStack(alignment: .firstTextBaseline, spacing: scale.tightSpacing) {
                    citationLine
                        .lineLimit(1)
                        .anchor(.citationText)
                    Spacer(minLength: 0)
                    if store.numbers, let key = store.citationDetailsKey {
                        PickerKeycap(glyph: key.glyph).centredOnCaps(of: citationFont).allowsHitTesting(false)
                    }
                }
            } trailing: {
                if store.added.count > 1 {
                    // How many references the citation holds, beside the disclosure that lists them.
                    // A round badge for one digit, a capsule for more, centred on the citation's capitals.
                    Text(store.added.count.formatted(.number.locale(PickerWords.locale)))
                        .macTextStyle(.caption).fontWeight(.semibold).monospacedDigit()
                        .padding(.horizontal, scale.tightSpacing)
                        .frame(minWidth: badge, minHeight: badge)
                        // Primary figures on the system fill read in light and dark; quaternary faded out in dark.
                        .foregroundStyle(.primary)
                        .background(.fill.secondary, in: Capsule())
                        .centredOnCaps(of: citationFont)
                        .accessibilityHidden(true)
                }
                Image(systemName: store.citationWarnings != nil ? "exclamationmark.triangle"
                      : store.citationDetailsOpen ? "chevron.up" : "chevron.down")
                    .macTextStyle(.subheadline)
                    .foregroundStyle(hovered ? .primary : .secondary)
                    .frame(width: scale.iconWidth)
                    .centredOnCaps(of: citationFont)
                    .accessibilityHidden(true)
                    .anchor(.citationDisclosure)
            }
            .foregroundStyle(store.citationShelfPending ? .secondary : .primary)
            .padding(.vertical, scale.spacing)
            .padding(.horizontal, scale.inset - scale.rowInset)
            .contentShape(scale.cardShape)
        }
        .buttonStyle(.plain)
        .disabled(!store.canOpenCitationDetails)
        .pointerStyle(store.canOpenCitationDetails ? .link : .default)
        .allowsWindowActivationEvents()
        .pickerKeyboardFocus(enabled: store.canOpenCitationDetails) {
            // The focused shelf is replaced when it opens. Let SwiftUI finish sending the key first.
            DispatchQueue.main.async {
                if store.panel?.pickerIsOpen == true, store.canOpenCitationDetails { toggleDetails() }
            }
        }
        .focused(focus, equals: .citation)
        .accessibilityLabel(title)
        // Never the shown preview: while one is pending it is the previous row's citation.
        .accessibilityValue([preview?.text, store.screen?.chosenLabel].compactMap { $0 }.joined(separator: ", "))
        .help([title, store.citationDetailsKey?.glyph].compactMap { $0 }.joined(separator: "  "))
        .contextMenu {
            if store.canOpenCitationDetails, !store.citationDetailsOpen, store.highlight == nil,
               let target = store.screen?.rowMenuTarget {
                Menu(store.title(.rowMenu)) {
                    ReferenceMenu(store: store, item: target)
                }
                Divider()
            }
            if store.canOpenCitationDetails, let preview {
                Button(PickerWords.text(.copyCitation)) { store.deliver(.copy) }
                if preview.entry != nil { Button(PickerWords.text(.copyEntry)) { store.deliver(.bibliography, copy: true) } }
                Divider()
            }
            CitationCommands(store: store)
        }
    }

    private var citationFont: NSFont { .systemFont(ofSize: scale.pointSize(.title3)) }
    private var badge: CGFloat { (scale.iconWidth * 0.75).rounded() }

    private var citationLine: Text {
        if let preview {
            Text(CitationText.styled(preview.display, fallback: preview.text, scale: scale, style: .title3))
        } else if let shown = store.screen?.shownPreview {
            // The citation shown before, while the highlighted one is formatted.
            Text(CitationText.styled(shown.display, fallback: shown.text, scale: scale, style: .title3))
        } else {
            Text(store.screen?.chosenLabel ?? "").font(scale.font(.title3))
        }
    }

    private var beak: some View {
        Group {
            if let image = PickerArt.image("pickerQuote", in: scheme) {
                Image(nsImage: image).resizable().scaledToFit()
            } else {
                Color.clear
            }
        }
        // As tall as the citation's line, in the icon column.
        .frame(width: scale.iconWidth, height: ceil(citationFont.ascender - citationFont.descender))
        .accessibilityHidden(true)
        .anchor(.citationQuote)
        .onDrag { [revision = store.state?.revision] in store.citationDrag(revision: revision) }
    }
}

/// Clicking the citation opens its references inline, as the format chooser
/// opens: the citation stays on top, its references below in the result rows,
/// and the selected reference's page and words around it under its row.
struct PickerCitationDetails: View {
    @ObservedObject var store: PickerStore
    let focus: FocusState<PickerControl?>.Binding
    @Environment(\.pickerLayout) private var scale
    @FocusState private var referencesFocused: Bool
    @State private var selectedReference: CitationTarget?
    @State private var listHeight: CGFloat = 0

    var body: some View {
        VStack(spacing: scale.spacing) {
            PickerCitationShelf(store: store, focus: focus)
            ScrollViewReader { scroll in
                ScrollView {
                    references
                        .background { PickerOverlayScroller().allowsHitTesting(false) }
                        .onGeometryChange(for: CGFloat.self) { ceil($0.size.height) } action: { listHeight = $0 }
                }
                .scrollBounceBehavior(.basedOnSize)
                .frame(height: max(1, min(listHeight, available)))
                .onChange(of: currentReference, initial: true) { _, item in
                    store.focusedReference = item
                    if let item { scroll.scrollTo(item) }
                }
                .onDisappear { store.focusedReference = nil }
            }
        }
        .padding(.top, store.searchVisible ? 0 : scale.spacing)
        .anchor(.results)
        .anchor(.emptyBody)
        .focusable()
        .focused($referencesFocused)
        .focusEffectDisabled()
        .onAppear { if store.editing == nil { referencesFocused = true } }
        .onChange(of: store.editing) { _, item in if item == nil { referencesFocused = true } }
        .onChange(of: store.citation.isEmpty) { _, empty in if empty { store.closeCitationDetails() } }
        .onKeyPress(keys: [.upArrow, .downArrow, .leftArrow, .rightArrow, Self.backspace, .deleteForward, .return, .space],
                    phases: .down) {
            referenceKey($0)
        }
    }

    /// The list fits its references, up to the room the picker has left.
    private var available: CGFloat {
        let shelf = store.anchors[.citation]?.height ?? 0
        return store.heightLimit - store.measurements.chromeHeight - shelf - 2 * scale.spacing
    }

    private var references: some View {
        VStack(alignment: .leading, spacing: 0) {
            if store.citationCommands.contains(where: { $0.id == .keepOrder || $0.id == .startOver }) {
                HStack {
                    if let keepOrder = store.action(.keepOrder), keepOrder.enabled {
                        Text(PickerWords.text(keepOrder.checked == true ? .orderKept : .orderStyle))
                            .macTextStyle(.subheadline).foregroundStyle(.secondary)
                        Button(keepOrder.label) { store.run(.keepOrder) }
                            .buttonStyle(.link)
                    }
                    Spacer()
                    Menu {
                        CitationCommands(store: store)
                    } label: {
                        Image(systemName: "ellipsis.circle")
                    }
                    .menuStyle(.borderlessButton)
                    .menuIndicator(.hidden)
                    .fixedSize()
                    .accessibilityLabel(store.title(.citationDetails))
                }
                .padding(.leading, scale.titleInset)
                .padding(.trailing, scale.inset)
                .padding(.vertical, scale.tightSpacing)
            }
            ForEach(Array(targets.enumerated()), id: \.element) { index, item in
                let entry = store.citation[index]
                let selected = currentReference == item
                ResultRow(row: entry.row, highlighted: selected, emphasized: selected && referencesFocused,
                          added: entry.added, note: entry.note, number: nil, density: store.density,
                          showItemType: store.showItemType, marksColumns: index == 0,
                          actions: RowActions(toggle: entry.added ? { remove(item) } : nil,
                                              page: { store.edit(entry.editTarget) }, removes: true))
                    .onTapGesture {
                        selectedReference = item
                        store.edit(entry.editTarget)
                    }
                    .contextMenu { CitationReferenceActions(store: store, item: item) }
                    .id(item)
                if store.editingTarget == item {
                    CitationFields(store: store, item: item)
                        .padding(.leading, scale.titleInset)
                        .padding(.trailing, scale.inset)
                        .padding(.vertical, scale.tightSpacing)
                }
            }
            if let warning = store.citationWarnings {
                PickerIconLine(symbol: "exclamationmark.triangle", name: "warning") { Text(warning) }
                    .macTextStyle(.subheadline).foregroundStyle(.secondary)
                    .padding(.horizontal, scale.inset)
                    .padding(.vertical, scale.tightSpacing)
            }
        }
    }

    private var targets: [CitationTarget] { store.citation.map { store.citationTarget(for: $0) } }

    private var currentReference: CitationTarget? {
        if let editing = store.editingTarget { return editing }
        if let selectedReference, let entry = store.entry(selectedReference) { return store.citationTarget(for: entry) }
        return targets.first
    }

    private func remove(_ item: CitationTarget) {
        let items = targets
        if let index = items.firstIndex(of: item) {
            selectedReference = items.dropFirst(index + 1).first ?? items.prefix(index).last
        }
        store.remove(item)
        referencesFocused = true
    }

    /// What the Delete key sends. SwiftUI's `.delete` is another character that no key press matches.
    private static let backspace = KeyEquivalent("\u{7F}")

    private func referenceKey(_ press: KeyPress) -> KeyPress.Result {
        let items = targets
        guard referencesFocused, store.editing == nil, let item = currentReference,
              let index = items.firstIndex(of: item) else { return .ignored }
        let backwards = press.key == .upArrow || press.key == .leftArrow
        // A keyboard marks its arrows and Forward Delete as function keys; only held keys count here.
        let held = press.modifiers.intersection([.command, .option, .shift, .control])
        if held == .option, press.key != .return, press.key != .space {
            // ⌥ with an arrow moves the reference within the citation.
            guard store.entry(item)?.added == true, [.upArrow, .downArrow, .leftArrow, .rightArrow].contains(press.key) else {
                return .ignored
            }
            selectedReference = item
            store.reorder(item, by: backwards ? -1 : 1)
            return .handled
        }
        guard held.isEmpty else { return .ignored }
        switch press.key {
        case .return, .space:
            // Starting the editor replaces the focused reference list's responder.
            DispatchQueue.main.async {
                if store.citationDetailsOpen, store.editing == nil { store.edit(item) }
            }
        case Self.backspace, .deleteForward:
            guard store.entry(item)?.added == true else { return .ignored }
            remove(item)
        default:
            selectedReference = items[min(max(0, index + (backwards ? -1 : 1)), items.count - 1)]
        }
        return .handled
    }
}

/// Back and the available delivery actions, with Return's action prominent.
struct PickerCitationDetailsFooter: View {
    @ObservedObject var store: PickerStore
    @Environment(\.pickerLayout) private var scale

    var body: some View {
        let delivers = store.screen?.enterAction == .deliver
        let copies = store.screen?.deliveryPlan.action == .copy
        let canDeliver = store.canRun(.deliver)
        HStack(spacing: scale.spacing) {
            // Back to the search, where the next reference joins this citation.
            Button {
                store.closeCitationDetails()
                store.focusSearch(caretAtEnd: true)
            } label: {
                Label(PickerWords.text(.detailsAdd), systemImage: "plus")
            }
            .anchor(.recoveryAction("Details Back"), if: ReviewState.requested != nil)
            Spacer(minLength: 0)
            if !delivers || !copies {
                Button(PickerWords.text(.editCopy)) { store.deliver(.copy) }
                    .disabled(!store.canRun(.copy))
                    .anchor(.recoveryAction("Details Copy"), if: ReviewState.requested != nil)
            }
            if delivers {
                ViewThatFits(in: .horizontal) {
                    Button(store.deliveryTitle) { store.deliver() }
                    Button(store.deliveryShortTitle) { store.deliver() }
                }
                .buttonStyle(.borderedProminent)
                .disabled(!canDeliver)
                .anchor(.systemButton, if: canDeliver && ReviewState.requested != nil)
                .anchor(.recoveryAction("Details Copy"), if: copies && ReviewState.requested != nil)
            }
        }
        .buttonStyle(.bordered)
        .controlSize(scale.footerControlSize)
        .padding(.horizontal, scale.inset)
        .padding(.vertical, scale.rowInset)
    }
}

private struct CitationCommands: View {
    @ObservedObject var store: PickerStore

    var body: some View {
        ForEach(store.citationCommands, id: \.id) { command in
            if let checked = command.checked {
                Toggle(command.label, isOn: Binding(get: { checked }, set: { _ in store.run(command.id) }))
            } else {
                Button(command.label) { store.run(command.id) }
            }
        }
    }
}

struct ReferenceMenu: View {
    @ObservedObject var store: PickerStore
    let item: ItemRef

    var body: some View {
        let groups = store.referenceMenu(for: item)
        ForEach(groups.indices, id: \.self) { index in
            let group = groups[index]
            let entries = ForEach(group.actions.indices, id: \.self) { i in
                Button(group.actions[i].label, action: group.actions[i].perform)
            }
            if let label = group.label {
                Menu(label) { entries }
            } else {
                entries
            }
        }
    }
}

private struct CitationReferenceActions: View {
    @ObservedObject var store: PickerStore
    let item: CitationTarget

    var body: some View {
        if let occurrence = store.entry(item)?.occurrence,
           let index = store.added.firstIndex(where: { $0.occurrence == occurrence }) {
            if let label = store.screen?.repeatReference {
                Button(label) { store.repeatReference(item) }
            }
            if index > 0 { Button(PickerWords.text(.moveEarlier)) { store.reorder(item, by: -1) } }
            if index < store.added.count - 1 { Button(PickerWords.text(.moveLater)) { store.reorder(item, by: 1) } }
            Button(PickerWords.text(.remove), role: .destructive) { store.remove(item) }
        }
    }
}
