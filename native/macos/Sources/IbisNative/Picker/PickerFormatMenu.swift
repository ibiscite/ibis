import AppKit
import SwiftUI

/// A format search reads the active reference draft without editing its query.
@MainActor
final class PickerFormatMode: ObservableObject {
    struct Read: Equatable {
        let query: String
        let revision: UInt64
    }
    struct Preview: Equatable {
        let id: String
        let revision: UInt64
    }

    @Published private(set) var selection: String?
    @Published private var loaded: (Read, PickerFormatMenu)?
    @Published private var rendered: (Preview, PickerFormatPreviewResult?)?
    private weak var store: PickerStore?

    init(store: PickerStore) { self.store = store }

    var read: Read? {
        guard let store, let state = store.state else { return nil }
        return Read(query: store.formatQuery, revision: state.revision)
    }
    var menu: PickerFormatMenu? { loaded.flatMap { $0.0 == read ? $0.1 : nil } }
    private var formats: [PickerFormatOption] { menu?.groups.flatMap(\.formats) ?? [] }
    private var selected: PickerFormatOption? { formats.first { $0.id == selection } }
    /// The chosen style's name, used as the preview heading.
    var selectedName: String? { selected?.name }
    var choice: Preview? {
        guard let id = selected?.id, let revision = read?.revision else { return nil }
        return Preview(id: id, revision: revision)
    }
    var previewPending: Bool { menu == nil || (choice != nil && rendered?.0 != choice) }
    var preview: PickerFormatPreviewResult? { rendered.flatMap { $0.0 == choice ? $0.1 : nil } }
    var canUse: Bool { selected != nil && store?.isChangingFormat == false }
    var canRemember: Bool { canUse && selected?.canRemember == true && menu?.rememberLabel != nil }

    func load(_ request: Read) async {
        if !request.query.isEmpty { try? await Task.sleep(for: .milliseconds(90)) }
        guard !Task.isCancelled,
              let reply = try? await store?.formatMenu(PickerFormatMenuRequest(
                query: request.query, revision: request.revision, selection: selection
              )),
              !Task.isCancelled, read == request else { return }
        loaded = (request, reply)
        selection = reply.preferredSelection
    }

    func render(_ request: Preview) async {
        let reply = try? await store?.previewFormat(PickerFormatPreviewRequest(id: request.id, revision: request.revision))
        guard !Task.isCancelled, choice == request else { return }
        rendered = (request, reply)
    }

    func select(_ id: String) {
        store?.closeWhyFormat(refocus: false)
        selection = id
    }

    func accept(remember: Bool = false) {
        guard let store, store.formatMode === self, canUse, let option = selected,
              !remember || canRemember else { return }
        store.closeFormatMenu()
        if remember { store.rememberFormat(option.id) }
        else { store.useFormatOnce(option.id) }
    }

    func handle(_ command: Selector) -> Bool {
        switch command {
        case #selector(NSResponder.moveUp(_:)), #selector(NSResponder.moveDown(_:)):
            guard !formats.isEmpty else { return true }
            let index = formats.firstIndex { $0.id == selection } ?? 0
            let next = index + (command == #selector(NSResponder.moveUp(_:)) ? -1 : 1)
            select(formats[min(max(0, next), formats.count - 1)].id)
        case #selector(NSResponder.insertNewline(_:)):
            accept()
        default:
            return false
        }
        return true
    }
}

struct PickerFormatChooser: View {
    @ObservedObject var store: PickerStore
    @ObservedObject var mode: PickerFormatMode
    let compact: Bool
    @Environment(\.pickerLayout) private var scale
    /// Where each line of the list ends, in the list's own space, so the list
    /// can end on a whole line rather than cut one at its edge.
    @State private var lineEnds: [String: CGFloat] = [:]
    @State private var listHeight: CGFloat = 0

    /// As tall as the room allows; a list taller than that ends on its last whole line.
    private var height: CGFloat {
        if compact { return scale.formatChooserHeight }
        let first = lineEnds.values.min() ?? scale.bodyPoints
        let room = max(first, min(scale.formatChooserHeight, store.heightLimit - store.measurements.chromeHeight))
        guard listHeight > room, let fitted = lineEnds.values.filter({ $0 <= room }).max(), fitted > 0 else { return room }
        return fitted
    }

    var body: some View {
        let read = mode.read
        let choice = mode.choice
        let layout = compact ? AnyLayout(VStackLayout(spacing: scale.tightSpacing))
                             : AnyLayout(HStackLayout(alignment: .top, spacing: 0))
        layout {
            formatList
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            Divider()
            ScrollView {
                preview
                    // Level with the list's first heading.
                    .padding(.top, scale.tightSpacing)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background { PickerOverlayScroller().allowsHitTesting(false) }
            }
            // As far from the divider as the list's selection is.
            .padding(.leading, scale.rowInset)
            .padding(.trailing, scale.inset)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
        .frame(height: height)
        .anchor(.results)
        .anchor(.emptyBody)

        Spacer(minLength: 0).fillsPicker()
        footer
            .padding(.horizontal, scale.inset)
            .padding(.vertical, scale.rowInset)
            .anchor(.footerChrome)
            .task(id: read) { if let read { await mode.load(read) } }
            .task(id: choice) { if let choice { await mode.render(choice) } }
    }

    @ViewBuilder private var formatList: some View {
        if let menu = mode.menu {
            if menu.groups.isEmpty {
                Text(PickerWords.text(.noFormats)).macTextStyle(.body).pickerTextColumn()
            } else {
                ScrollViewReader { scroll in
                    ScrollView {
                        LazyVStack(alignment: .leading, spacing: 0) {
                            ForEach(menu.groups, id: \.label) { group in
                                Section {
                                    ForEach(group.formats, id: \.id) { option in
                                        formatRow(option).id(option.id).recordingEnd(option.id, in: $lineEnds)
                                    }
                                } header: {
                                    SectionHeading(title: group.label).pickerTextColumn()
                                        .recordingEnd("heading \(group.label)", in: $lineEnds)
                                }
                            }
                        }
                        .scrollTargetLayout()
                        .coordinateSpace(.named(formatLines))
                        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { listHeight = $0 }
                        .background { PickerOverlayScroller().allowsHitTesting(false) }
                    }
                    // Scrolling stops on a line's top, so the list's edges stay on whole lines.
                    .scrollTargetBehavior(.viewAligned)
                    .onChange(of: mode.selection, initial: true) { _, next in if let next { scroll.scrollTo(next) } }
                    .onChange(of: menu.groups) { lineEnds = [:] }
                }
            }
        } else {
            ProgressView().controlSize(scale.chipControlSize).pickerTextColumn()
        }
    }

    @ViewBuilder private var preview: some View {
        if let explanation = store.explainingFormat {
            FormatExplanationView(explanation: explanation, title: store.title(.whyFormat),
                                  useOnce: { store.closeFormatMenu(); store.useFormatOnce($0) },
                                  makeDefault: { store.closeFormatMenu(); store.changeFormat($0) })
        } else if mode.previewPending {
            ProgressView().controlSize(scale.chipControlSize)
        } else if let result = mode.preview, let citation = result.citation, let sample = result.sample {
            VStack(alignment: .leading, spacing: scale.spacing) {
                if let name = mode.selectedName {
                    Text(name).macTextStyle(.subheadline).fontWeight(.semibold)
                        .measured("format.preview")
                        .fixedSize(horizontal: false, vertical: true)
                        .accessibilityAddTraits(.isHeader)
                }
                PickerSamplePage(sample: sample, citation: citation, entry: result.entry)
            }
        } else if let result = mode.preview, result.citation != nil || result.entry != nil {
            VStack(alignment: .leading, spacing: scale.spacing) {
                if let citation = result.citation { previewLine(citation) }
                if let entry = result.entry { previewLine(entry) }
            }
        } else {
            Text(PickerWords.text(.formatPreviewUnavailable)).macTextStyle(.body).foregroundStyle(.secondary)
        }
    }

    private func previewLine(_ line: PickerPeekText) -> some View {
        VStack(alignment: .leading, spacing: scale.tightSpacing) {
            Text(line.label).macTextStyle(.subheadline).fontWeight(.semibold)
                .accessibilityAddTraits(.isHeader)
            Text(CitationText.styled(line.display, fallback: line.text, scale: scale, singleLine: false))
                .textSelection(.enabled)
        }
    }

    /// Words are never cut: with larger text the way back is its arrow alone, then the buttons stand one above another.
    private var footer: some View {
        ViewThatFits(in: .horizontal) {
            if !compact {
                HStack(spacing: scale.spacing) { backButton; options; Spacer(minLength: 0); useButtons }.lineLimit(1)
                HStack(spacing: scale.spacing) {
                    backButton.labelStyle(.iconOnly); options; Spacer(minLength: 0); useButtons
                }.lineLimit(1)
            }
            VStack(alignment: .trailing, spacing: scale.tightSpacing) { backButton; options; useButtons }
                .frame(maxWidth: .infinity, alignment: .trailing)
        }
        // Every footer control is one bordered button at one size.
        .buttonStyle(.bordered)
        .controlSize(scale.footerControlSize)
    }

    private var backButton: some View {
        Button { store.closeFormatMenu() } label: {
            Label(PickerWords.text(.formatBackToReferences), systemImage: "chevron.backward")
        }
        .help(PickerWords.text(.formatBackToReferences))
        .anchor(.recoveryAction("Format Back"), if: ReviewState.requested != nil)
    }

    @ViewBuilder private var options: some View {
        if let menu = mode.menu { formatOptions(menu) }
    }

    @ViewBuilder private var useButtons: some View {
        if let label = mode.menu?.rememberLabel {
            Button(label) { mode.accept(remember: true) }.disabled(!mode.canRemember)
                .anchor(.recoveryAction("Remember Format"), if: mode.canRemember && ReviewState.requested != nil)
        }
        Button(PickerWords.text(.useOnce)) { mode.accept() }
            .buttonStyle(.borderedProminent)
            .disabled(!mode.canUse)
            .anchor(.systemButton, if: mode.canUse && ReviewState.requested != nil)
    }

    private func formatOptions(_ menu: PickerFormatMenu) -> some View {
        Menu(PickerWords.text(.formatOptions)) {
            if !menu.projects.isEmpty, let scope = store.formatScope {
                Menu(menu.projectLabel) {
                    Button(menu.noProjectLabel) { store.changeFormat(.selectProject(expected: scope, project: nil)) }
                    ForEach(menu.projects, id: \.self) { project in
                        Button(project) { store.changeFormat(.selectProject(expected: scope, project: project)) }
                    }
                }
            }
            if !menu.locales.isEmpty {
                Menu(menu.localeLabel) {
                    Button(menu.defaultLocaleLabel) { store.changeFormat(.citationLocale(locale: nil)) }
                    ForEach(menu.locales, id: \.id) { locale in
                        Button(locale.label) { store.changeFormat(.citationLocale(locale: locale.id)) }
                    }
                }
            }
            if store.state?.formatHeld == true {
                let saved = store.catalog?.formats.first { $0.id == store.formatScope?.format }?.name
                let label = saved.map { PickerWords.text(.formatLibraryUsual, $0) } ?? PickerWords.text(.formatDefault)
                Button(label) {
                    store.closeFormatMenu()
                    store.useFormatOnce(nil)
                }
            }
            if let owner = store.screen?.rememberedFormatOwner {
                Button(PickerWords.text(.formatForget, owner)) { store.forgetFormat() }
            }
            if store.explainingFormat != nil {
                Button(PickerWords.text(.showPreview)) { store.closeWhyFormat() }
            } else if store.canRun(.whyFormat) {
                Button(store.title(.whyFormat)) { store.openWhyFormat() }
            }
        }
        .menuStyle(.button)
        .fixedSize()
        .anchor(.recoveryAction("Format Options"), if: ReviewState.requested != nil)
    }

    private func formatRow(_ option: PickerFormatOption) -> some View {
        let selected = mode.selection == option.id
        let current = option.id == store.state?.format
        let pin = PickerWords.text(option.pinned ? .unpinFormat : .pinFormat)
        // The format in use is checked in the icon column, as a menu checks its item.
        return PickerIconLine(alignment: .center) {
            PickerSymbol(name: "checkmark").macTextStyle(.body)
                .opacity(current ? 1 : 0).accessibilityHidden(true)
        } content: {
            Button { mode.select(option.id) } label: {
                // Editions and variants often differ only in the middle of a long name.
                Text(option.name).macTextStyle(.body)
                    .lineLimit(nil)
                    .multilineTextAlignment(.leading)
                    .fixedSize(horizontal: false, vertical: true)
                    .measured("format.row \(option.id)")
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help(option.name)
            .accessibilityLabel(option.name)
            .accessibilityValue(current ? PickerWords.text(.currentFormat) : "")
            .accessibilityAddTraits(selected ? .isSelected : [])
        } trailing: {
            RowButton(symbol: option.pinned ? "star.fill" : "star", label: option.pinned ? .unpinFormat : .pinFormat,
                      ink: MacLayout.selectionInk(selected, otherwise: .secondary), animatesSymbol: false) {
                store.changeFormat(.pin(format: option.id, pinned: !option.pinned))
            }
            .accessibilityLabel(pin)
        }
        .foregroundStyle(MacLayout.selectionInk(selected))
        .pickerRow(fill: selected ? MacLayout.selection(true) : .clear, compact: true)
    }
}

/// The format list's own space, where its lines' ends are measured.
private let formatLines = "formatLines"

private extension View {
    /// Records where this line ends in the format list's space.
    func recordingEnd(_ id: String, in ends: Binding<[String: CGFloat]>) -> some View {
        onGeometryChange(for: CGFloat.self) { $0.frame(in: .named(formatLines)).maxY } action: { ends.wrappedValue[id] = $0 }
    }
}
