import SwiftUI

/// Reserve both lines so editing a locator never moves the citation.
struct PickerCitationShelf: View {
    @ObservedObject var store: PickerStore
    let focus: FocusState<PickerControl?>.Binding
    @Environment(\.colorScheme) private var scheme

    @Environment(\.pickerLayout) private var scale
    @State private var hovered = false

    private var preview: PickerPreviewResult? { store.screen?.preview }
    private var title: String { PickerWords.text(.editCitationLabel) }

    var body: some View {
        // The button fills the card, so the whole card takes the click: its content insets itself.
        button
            .overlayPreferenceValue(Text.LayoutKey.self) { layouts in
                GeometryReader { proxy in
                    if let page = pageToAdd, let place = layouts.lazy.compactMap({ shown in
                        shown.layout.addPage.map { $0.offsetBy(dx: proxy[shown.origin].x, dy: proxy[shown.origin].y) }
                    }).first { addPage(page, at: place) }
                }
            }
            .popover(isPresented: Binding(get: { store.editingInPopover && !store.citationDetailsOpen },
                                          set: { if !$0, store.editingInPopover, !store.citationDetailsOpen { store.closeEditing() } })) {
                if let item = store.editingTarget { CitationPopover(store: store, item: item) }
            }
            .pickerCard()
            .onHover { hovered = $0 }
            .anchor(.citation)
            .padding(.horizontal, scale.rowInset)
    }

    /// The words stand where the page will, so they are a button of their own over the citation's text.
    private func addPage(_ page: PickerAddPage, at place: CGRect) -> some View {
        Button { store.addPage(page.target) } label: { Color.clear.contentShape(Rectangle()) }
            .buttonStyle(.plain)
            .pointerStyle(.link)
            .allowsWindowActivationEvents()
            .accessibilityLabel(page.description)
            .help([page.description, store.key(for: .page)?.glyph].compactMap { $0 }.joined(separator: "  "))
            .frame(width: place.width + scale.tightSpacing, height: max(place.height, scale.iconWidth))
            .popover(isPresented: Binding(get: { store.addingPage }, set: { if !$0, store.addingPage { store.closeEditing() } }),
                     arrowEdge: .top) {
                if let item = store.editingTarget { PageField(store: store, item: item) }
            }
            .position(x: place.midX, y: place.midY)
    }

    /// The engine says when a page is likely wanted. The words stand here only while they can be pressed.
    private var pageToAdd: PickerAddPage? {
        guard preview != nil, !store.citationShelfPending, !store.citationDetailsOpen, !store.practicing,
              store.canRun(.page) else { return nil }
        return store.screen?.addPage
    }

    private func toggleDetails() {
        if store.citationDetailsOpen || store.editingInPopover { store.closeCitationDetails() }
        else { store.openCitationDetails() }
    }

    private var button: some View {
        Button(action: toggleDetails) {
            // The beak in the icon column, the citation on the text column, the disclosure in the action column.
            PickerIconLine {
                beak.centredOnCaps(of: citationFont)
            } content: {
                HStack(alignment: .firstTextBaseline, spacing: scale.tightSpacing) {
                    VStack(alignment: .leading, spacing: scale.tightSpacing) {
                        if let line = store.screen?.replaces {
                            Text(line).macTextStyle(.subheadline).foregroundStyle(supportingInk)
                                .lineLimit(1).truncationMode(.middle)
                        }
                        citationLine
                            .lineLimit(2)
                            .anchor(.citationText)
                        if let line = store.screen?.leftOut {
                            Text(line).macTextStyle(.subheadline).fixedSize(horizontal: false, vertical: true)
                        }
                    }
                    Spacer(minLength: 0)
                    if let key = store.citationDetailsKey {
                        PickerKeycap(glyph: key.glyph).opacity(store.numbers ? 1 : 0).centredOnCaps(of: citationFont).allowsHitTesting(false)
                    }
                }
            } trailing: {
                if let disclosure = store.screen?.disclosure {
                    Text(disclosure).macTextStyle(.subheadline).lineLimit(1)
                        .foregroundStyle(hovered ? Color.primary : supportingInk)
                        .centredOnCaps(of: citationFont)
                }
                Image(systemName: store.citationWarnings != nil ? "exclamationmark.triangle"
                      : store.citationDetailsOpen ? "chevron.up" : "chevron.down")
                    .macTextStyle(.subheadline)
                    .foregroundStyle(hovered ? Color.primary : supportingInk)
                    .frame(width: scale.iconWidth)
                    .centredOnCaps(of: citationFont)
                    .accessibilityHidden(true)
                    .anchor(.citationDisclosure)
            }
            // Room for two lines in one: a longer citation never moves the buttons below. A picker
            // under 22 lines of text keeps that line for its results.
            .frame(minHeight: (store.heightLimit < 22 * scale.bodyPoints ? 1 : 2) * ceil(citationFont.ascender - citationFont.descender + citationFont.leading))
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
            // Let SwiftUI finish sending the key before focus moves to the editor.
            DispatchQueue.main.async {
                if store.panel?.pickerIsOpen == true, store.canOpenCitationDetails { toggleDetails() }
            }
        }
        .focused(focus, equals: .citation)
        .accessibilityLabel(title)
        // Never the shown preview: while one is pending it is the previous row's citation.
        .accessibilityValue([store.screen?.replaces, preview?.text, store.screen?.chosenLabel, store.screen?.leftOut].compactMap { $0 }.joined(separator: ", "))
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

    private var citationLine: Text {
        if let preview {
            withPage(CitationText.styled(preview.display, fallback: preview.text, scale: scale, style: .title3))
        } else if let shown = store.screen?.shownPreview {
            // The citation shown before, while the highlighted one is formatted.
            Text(CitationText.styled(shown.display, fallback: shown.text, scale: scale, style: .title3))
        } else {
            Text(store.screen?.chosenLabel ?? "").font(scale.font(.title3))
        }
    }

    /// The words stand where the format writes a page.
    private func withPage(_ citation: AttributedString) -> Text {
        guard let page = pageToAdd else { return Text(citation) }
        let word = Text(page.label.replacing(" ", with: "\u{00a0}")).font(scale.font(.body))
            .underline(pattern: .dot).foregroundStyle(supportingInk).customAttribute(AddPage())
        let before = CitationText.styled(page.before, scale: scale, style: .title3)
        let after = CitationText.styled(page.after, scale: scale, style: .title3)
        return Text("\(Text(before))\(word)\(Text(after))")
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

private struct AddPage: TextAttribute {}

/// One field, as a page is one small thing. Return or a click elsewhere keeps what was typed, Escape does
/// not. Nothing changes behind it before that: a page adds the reference, which starts the next search.
private struct PageField: View {
    @ObservedObject var store: PickerStore
    let item: CitationTarget
    @State private var page = ""
    private var scale: PickerScale { PickerScale(store.textSize) }

    var body: some View {
        let term = store.locatorKind(for: item)
        let name = store.catalog?.locators.first { $0.term == term }?.name ?? PickerWords.text(.page)
        LabeledContent(name) {
            NativeTextField(
                text: page, focusOnAttach: true, label: name, style: .inset,
                register: { store.locatorField = $0 },
                clicked: { store.reportInput(.page, mouse: true) },
                command: { command in
                    let cancels = command == #selector(NSResponder.cancelOperation(_:))
                    guard cancels || command == #selector(NSResponder.insertNewline(_:)) else { return false }
                    if cancels { page = "" }
                    // Let AppKit finish the field editor's key event before removing it.
                    DispatchQueue.main.async { store.closeEditing() }
                    return true
                },
                change: { page = $0 }
            )
            .pickerFieldSurface(scale)
            .frame(width: 9 * scale.bodyPoints)
        }
        .padding(scale.columnGap)
        .environment(\.pickerScale, scale)
        .environment(\.backgroundMaterial, .regular)
        .onDisappear {
            let typed = page.trimmingCharacters(in: .whitespaces)
            if !typed.isEmpty { store.changeLocator(item, value: typed) }
        }
    }
}

private struct CitationPopover: View {
    @ObservedObject var store: PickerStore
    let item: CitationTarget

    var body: some View {
        let scale = PickerScale(store.textSize)
        VStack(alignment: .leading, spacing: scale.columnGap) {
            CitationFields(store: store, item: item, showsTitle: true)
            HStack {
                if store.citation.count == 1 {
                    Menu {
                        CitationReferenceActions(store: store, item: item)
                    } label: {
                        Image(systemName: "ellipsis.circle")
                    }
                    .fixedSize()
                    .accessibilityLabel(store.title(.citationDetails))
                }
                Spacer()
                Button(PickerWords.text(.cancel)) { store.closeEditing() }
                Button(PickerWords.text(.done)) { store.applyCitationDraft() }
            }
        }
        .frame(width: 24 * scale.bodyPoints)
        .padding(scale.columnGap)
        .onDisappear { store.returnFromPopover() }
    }
}

private extension Text.Layout {
    var addPage: CGRect? {
        lazy.flatMap { $0 }.first { $0[AddPage.self] != nil }?.typographicBounds.rect
    }
}

/// The references replace results. One row at a time owns the locator fields.
struct PickerCitationDetails: View {
    @ObservedObject var store: PickerStore
    @Environment(\.pickerLayout) private var scale
    @FocusState private var referencesFocused: Bool
    @State private var selectedReference: CitationTarget?
    @State private var listHeight: CGFloat = 0

    var body: some View {
        VStack(spacing: scale.spacing) {
            editorActions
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
        store.heightLimit - store.measurements.chromeHeight - actionHeight - 2 * scale.spacing
    }

    @State private var actionHeight: CGFloat = 0

    private var editorActions: some View {
        HStack {
            Button { store.closeCitationDetails() } label: {
                Label(PickerWords.text(.citationBack), systemImage: "chevron.backward")
            }
            .anchor(.recoveryAction("Details Back"), if: ReviewState.requested != nil)
            Spacer()
            if store.screen?.deliveryPlan.action != .copy {
                Button(PickerWords.text(.editCopy)) { store.deliver(.copy) }
                    .disabled(!store.canRun(.copy))
                    .anchor(.recoveryAction("Details Copy"), if: ReviewState.requested != nil)
            }
        }
        .controlSize(scale.footerControlSize)
        .padding(.horizontal, scale.inset)
        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { actionHeight = $0 }
    }

    private var references: some View {
        VStack(alignment: .leading, spacing: 0) {
            if store.citationCommands.contains(where: { $0.id == .keepOrder || $0.id == .startOver }) {
                HStack {
                    if let keepOrder = store.action(.keepOrder), keepOrder.enabled {
                        Text(PickerWords.text(keepOrder.checked == true ? .orderKept : .orderStyle))
                            .macTextStyle(.subheadline).foregroundStyle(supportingInk)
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
                          added: entry.added, note: entry.note, number: nil, size: store.density,
                          showItemType: store.showItemType, marksColumns: index == 0,
                          actions: RowActions(toggle: entry.added ? { remove(item) } : nil,
                                              page: { store.editInContext(entry.editTarget) }, removes: true))
                    .onTapGesture {
                        selectedReference = item
                        store.editInContext(entry.editTarget)
                    }
                    .contextMenu { CitationReferenceActions(store: store, item: item) }
                    .popover(isPresented: Binding(get: { store.editingInPopover && store.editingTarget == item },
                                                  set: { if !$0, store.editingInPopover, store.editingTarget == item { store.closeEditing() } })) {
                        CitationPopover(store: store, item: item)
                    }
                    .id(item)
                if store.editingTarget == item, !store.editingInPopover {
                    CitationFields(store: store, item: item)
                        .padding(.leading, scale.titleInset)
                        .padding(.trailing, scale.inset)
                        .padding(.vertical, scale.tightSpacing)
                }
            }
            if let warning = store.citationWarnings {
                PickerIconLine(symbol: "exclamationmark.triangle", name: "warning") { Text(warning) }
                    .macTextStyle(.subheadline).foregroundStyle(supportingInk)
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
                if store.citationDetailsOpen, store.editing == nil, let entry = store.entry(item) {
                    store.editInContext(entry.editTarget)
                }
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

private extension PickerActionKey {
    var menuShortcut: KeyboardShortcut? {
        guard key.count == 1, let character = key.first else { return nil }
        var flags: EventModifiers = []
        if modifiers.contains(.command) { flags.insert(.command) }
        if modifiers.contains(.control) { flags.insert(.control) }
        if modifiers.contains(.option) { flags.insert(.option) }
        if modifiers.contains(.shift) { flags.insert(.shift) }
        return KeyboardShortcut(KeyEquivalent(character), modifiers: flags)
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
                let entry = group.actions[i]
                Button(entry.label, action: entry.perform)
                    .keyboardShortcut(entry.binding?.menuShortcut)
            }
            if let label = group.label {
                Section(label) { entries }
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
                Button(label) {
                    if store.editingInPopover { store.applyCitationDraft() }
                    store.repeatReference(item)
                }
            }
            if index > 0 { Button(PickerWords.text(.moveEarlier)) { store.reorder(item, by: -1) } }
            if index < store.added.count - 1 { Button(PickerWords.text(.moveLater)) { store.reorder(item, by: 1) } }
            Button(PickerWords.text(.remove), role: .destructive) {
                if store.editingInPopover { store.closeEditing() }
                store.remove(item)
            }
        }
    }
}
