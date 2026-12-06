import AppKit
import SwiftUI

struct PickerFormatPopover: View {
    @ObservedObject var store: PickerStore
    let grid: PickerGrid
    @State private var query = ""
    @State private var menu: PickerFormatMenu?
    @State private var highlighted: String?
    @State private var keyboardHighlight: String?
    @State private var preview: PickerFormatPreviewResult?
    @State private var remember = false
    @State private var field: NSTextField?

    private struct Read: Equatable {
        let query: String
        let revision: UInt64?
    }

    private struct Preview: Equatable {
        let id: String?
        let revision: UInt64?
    }

    private var formats: [PickerFormatOption] { menu?.groups.flatMap(\.formats) ?? [] }

    var body: some View {
        let read = Read(query: query, revision: store.state?.revision)
        let choice = Preview(id: highlighted, revision: read.revision)
        let side = CGFloat(LayoutTokens.pickerFormatPopover) * grid.s
        VStack(alignment: .leading, spacing: 8 * grid.s) {
            NativeTextField(
                text: query, placeholder: PickerWords.text(.searchFormats),
                font: grid.fieldFont(.body), register: { field = $0 },
                command: handle, change: { query = $0 }
            )
            if let label = menu?.rememberLabel {
                Toggle(label, isOn: $remember).toggleStyle(.checkbox)
                    .disabled(formats.first(where: { $0.id == highlighted })?.canRemember == false)
            }
            if let remembered = menu?.rememberedFormat {
                Text(PickerWords.text(.rememberedFormat, remembered))
                    .pickerText(.quiet, grid).lineLimit(1)
            }
            ScrollViewReader { scroll in
                ScrollView {
                    VStack(alignment: .leading, spacing: 2 * grid.s) {
                        if let menu, menu.groups.isEmpty {
                            Text(PickerWords.text(.noFormats)).pickerText(.quiet, grid)
                        }
                        ForEach(menu?.groups ?? [], id: \.label) { group in
                            Text(group.label).pickerText(.heading, grid)
                                .padding(.top, 4 * grid.s)
                                .accessibilityAddTraits(.isHeader)
                            ForEach(group.formats, id: \.id) { option in
                                formatRow(option).id(option.id)
                            }
                        }
                    }
                }
                .onChange(of: keyboardHighlight) { _, next in
                    if let next { scroll.scrollTo(next) }
                }
            }
            if let preview, preview.citation != nil {
                Divider()
                if let citation = preview.citation { previewLine(citation) }
                if let entry = preview.entry { previewLine(entry) }
            }
            if store.state?.formatHeld == true || menu?.rememberedFormat != nil || store.canRun(.whyFormat) {
                Divider()
                Menu(store.screen?.formatName ?? PickerWords.text(.format)) {
                    if store.state?.formatHeld == true {
                        Button(PickerWords.text(.formatDefault)) {
                            store.closeFormatMenu()
                            store.useFormatOnce(nil)
                        }
                    }
                    if let owner = store.screen?.rememberedFormatOwner {
                        Button(PickerWords.text(.formatForget, owner)) {
                            store.closeFormatMenu()
                            store.forgetFormat()
                        }
                    }
                    if store.canRun(.whyFormat) {
                        Button(store.title(.whyFormat)) {
                            store.closeFormatMenu(refocus: false)
                            store.openWhyFormat()
                        }
                    }
                }
                .menuStyle(.borderlessButton)
                .fixedSize()
            }
        }
        .pickerText(.body, grid)
        .padding(12 * grid.s)
        .frame(width: side, height: min(side, store.panel?.frame.height ?? side))
        .onAppear {
            if ReviewState.requested == .formatPopover { query = ReviewState.reviewFormatQuery }
            Task { @MainActor in field?.focus() }
        }
        .task(id: read) {
            guard let revision = read.revision else { return }
            let next = try? await store.formatMenu(PickerFormatMenuRequest(query: read.query, revision: revision))
            guard !Task.isCancelled else { return }
            menu = next
            if !formats.contains(where: { $0.id == highlighted }) {
                highlighted = formats.first?.id
            }
        }
        .task(id: choice) {
            preview = nil
            guard let id = choice.id, let revision = choice.revision else { return }
            let next = try? await store.previewFormat(PickerFormatPreviewRequest(id: id, revision: revision))
            guard !Task.isCancelled else { return }
            preview = next
            if ReviewState.requested == .formatPopover, next?.citation != nil {
                ReviewState.formatPreviewReady = true
            }
        }
    }

    private func formatRow(_ option: PickerFormatOption) -> some View {
        let selected = highlighted == option.id
        return HStack(spacing: 4 * grid.s) {
            Button { choose(option) } label: {
                HStack {
                    Text(option.name).lineLimit(1)
                    Spacer(minLength: 0)
                    if option.id == store.state?.format {
                        Image(systemName: "checkmark").accessibilityHidden(true)
                    }
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            Button {
                store.changeFormat(.pin(format: option.id, pinned: !option.pinned))
            } label: {
                Image(systemName: option.pinned ? "star.fill" : "star")
                    .frame(width: 22 * grid.s, height: 22 * grid.s)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(PickerWords.text(option.pinned ? .unpinFormat : .pinFormat))
        }
        .pickerText(.body, grid, selected: selected)
        .padding(.horizontal, 6 * grid.s)
        .frame(minHeight: 24 * grid.s)
        .background(selected ? PickerGrid.selectionFill : .clear, in: RoundedRectangle(cornerRadius: 6 * grid.s))
        .onHover { if $0 { highlighted = option.id } }
    }

    private func previewLine(_ line: PickerPeekText) -> some View {
        Text(CitationText.styled(line.display, fallback: line.text, grid: grid))
            .pickerText(.citation, grid)
            .lineLimit(LayoutTokens.pickerPreviewLines)
            .help(line.text)
            .accessibilityLabel(Text("\(line.label): \(line.text)"))
    }

    private func choose(_ option: PickerFormatOption) {
        store.closeFormatMenu()
        if remember, option.canRemember { store.rememberFormat(option.id) }
        else { store.useFormatOnce(option.id) }
    }

    private func handle(_ command: Selector) -> Bool {
        switch command {
        case #selector(NSResponder.moveUp(_:)), #selector(NSResponder.moveDown(_:)):
            guard !formats.isEmpty else { return true }
            let index = formats.firstIndex { $0.id == highlighted } ?? 0
            let next = index + (command == #selector(NSResponder.moveUp(_:)) ? -1 : 1)
            highlighted = formats[min(max(0, next), formats.count - 1)].id
            keyboardHighlight = highlighted
        case #selector(NSResponder.insertNewline(_:)):
            if let option = formats.first(where: { $0.id == highlighted }) { choose(option) }
        case #selector(NSResponder.cancelOperation(_:)):
            store.closeFormatMenu()
        default:
            return false
        }
        return true
    }
}
