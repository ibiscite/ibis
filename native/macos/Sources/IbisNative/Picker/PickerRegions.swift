import SwiftUI

struct PickerSearchOptions: View {
    @ObservedObject var store: PickerStore
    let grid: PickerGrid
    let focus: FocusState<PickerControl?>.Binding

    var body: some View {
        HStack(spacing: 8 * grid.s) {
            ScrollView(.horizontal) {
                HStack(spacing: 6 * grid.s) {
                    ForEach(store.screen?.filters ?? [], id: \.start) { filter in
                        let label = PickerWords.text(.removeFilter, filter.label)
                        let remove: () -> Void = {
                            guard let query = store.state?.query else { return }
                            store.send(.removeFilter(query: query, start: filter.start))
                            store.focusSearch()
                        }
                        Button(action: remove) {
                            Label(filter.label, systemImage: "xmark.circle").labelStyle(.titleAndIcon)
                        }
                        .buttonStyle(.bordered)
                        .pickerKeyboardFocus(activate: remove)
                        .focused(focus, equals: .filter(filter.start))
                        .accessibilityLabel(label)
                        .help(label)
                    }
                }
            }
            .scrollIndicators(.hidden)
            if let label = store.screen?.chosenLabel, !store.query.isEmpty {
                PickerTextAction(label, grid: grid, style: .menu, perform: store.openCitationMenu)
                    .pickerKeyboardFocus()
                    .focused(focus, equals: .references)
                    .fixedSize()
                    .anchor(.citation)
            }
        }
        .pickerText(.quiet, grid)
        .padding(.horizontal, grid.edge)
        .frame(height: grid.status)
    }
}

struct PickerPreviewStrip: View {
    @ObservedObject var store: PickerStore
    let preview: PickerPreviewResult
    let grid: PickerGrid
    let focus: FocusState<PickerControl?>.Binding

    var body: some View {
        HStack(spacing: 12 * grid.s) {
            Button(action: store.citationClicked) {
                VStack(alignment: .leading, spacing: 2 * grid.s) {
                    Text(CitationText.styled(preview.display, fallback: preview.text, grid: grid))
                        .pickerText(.citation, grid)
                        .lineLimit(preview.entry == nil ? LayoutTokens.pickerPreviewLines : 1)
                    if let entry = preview.entry {
                        Text(CitationText.styled(entry.display, fallback: entry.text, grid: grid))
                            .pickerText(.quiet, grid)
                            .lineLimit(1)
                            .accessibilityLabel(Text("\(entry.label): \(entry.text)"))
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .buttonStyle(.plain)
            .pickerKeyboardFocus(activate: store.citationClicked)
            .focused(focus, equals: .citation)
            .help([preview.text, preview.entry?.text].compactMap { $0 }.joined(separator: "\n"))
            .contextMenu {
                Button(PickerWords.text(.copyCitation)) { store.deliver(copyOnly: true) }
                if preview.entry != nil {
                    Button(PickerWords.text(.copyEntry), action: store.copyBibliography)
                }
            }
            .anchor(.citation, if: !store.showsSearchOptions || store.query.isEmpty)
            if let warnings = store.citationWarnings {
                Label(warnings, systemImage: "exclamationmark.triangle")
                    .pickerText(.quiet, grid)
                    .lineLimit(1)
                    .frame(maxWidth: 140 * grid.s, alignment: .trailing)
                    .help(warnings)
            }
            if let notice = store.engineNotice, notice.placement == .preview {
                PickerNoticeLine(notice: notice, store: store, grid: grid, focus: focus, besidePreview: true)
                    .frame(maxWidth: 230 * grid.s)
            }
        }
        .padding(.horizontal, grid.edge)
        .frame(height: grid.preview)
    }
}

struct PickerActionRow: View {
    @ObservedObject var store: PickerStore
    let grid: PickerGrid
    let focus: FocusState<PickerControl?>.Binding

    var body: some View {
        HStack(spacing: 12 * grid.s) {
            format
            PickerTextAction(store.title(.actions), grid: grid, style: .command) {
                store.reportButton(.actions)
                store.openActionsMenu()
            }
            .pickerKeyboardFocus()
            .focused(focus, equals: .actions)
            .help([store.title(.actions), store.key(for: .actions)?.glyph].compactMap { $0 }.joined(separator: "  "))
            .anchor(.actions)
            Spacer(minLength: 0)
            if store.screen?.enterAction == .deliver {
                ViewThatFits(in: .horizontal) {
                    primary(store.deliveryTitle)
                    primary(store.deliveryShortTitle)
                }
                .pickerKeyboardFocus(enabled: enabled, activate: deliver)
                .focused(focus, equals: .delivery)
                .anchor(.delivery)
            }
        }
        .padding(.horizontal, grid.edge)
        .frame(height: grid.footer)
    }

    private var format: some View {
        PickerTextAction(PickerWords.text(.format), grid: grid, style: .menu, perform: store.openFormatMenu)
            .disabled(!store.canRun(.format))
            .pickerKeyboardFocus(enabled: store.canHoldFocus(.format, focused: focus.wrappedValue),
                                 activate: store.openFormatMenu)
            .focused(focus, equals: .format)
            .help(store.screen?.formatContext ?? store.screen?.formatName ?? "")
            .accessibilityLabel(store.screen?.formatAccessibilityLabel ?? PickerWords.text(.format))
            .anchor(.format)
            .popover(isPresented: Binding(
                get: { store.formatMenuOpen || store.explainingFormat != nil },
                set: { if !$0 { store.closeFormatMenu(); store.closeWhyFormat() } }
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
                } else {
                    PickerFormatPopover(store: store, grid: grid)
                }
            }
    }

    private var enabled: Bool { store.canRun(store.optionHeld ? .copy : .deliver) }

    private func deliver() { store.deliver(copyOnly: store.optionHeld) }

    private func primary(_ title: String) -> some View {
        Button(action: deliver) {
            Text(title).font(grid.textFont(.action)).lineLimit(1).fixedSize()
        }
        .buttonStyle(.borderedProminent)
        .disabled(!enabled)
        .help(store.screen?.deliveryPlan.action == .paste
              ? [PickerWords.text(.copyInstead), store.key(for: .copy)?.glyph].compactMap { $0 }.joined(separator: "  ")
              : store.deliveryTitle)
        .accessibilityLabel(store.deliveryTitle)
    }
}

struct PickerKeyboardHelp: View {
    @ObservedObject var store: PickerStore
    let keys: [PickerKey]
    let grid: PickerGrid

    var body: some View {
        VStack(alignment: .leading, spacing: 12 * grid.s) {
            HStack {
                Text(store.title(.keyboardHelp)).pickerText(.panelTitle, grid)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                Button {
                    store.keyboardHelpOpen = false
                    store.focusSearch()
                } label: {
                    Image(systemName: "xmark").padding(6 * grid.s)
                }
                .buttonStyle(.borderless)
                .accessibilityLabel(PickerWords.text(.closeWindow))
            }
            ScrollView {
                VStack(alignment: .leading, spacing: 8 * grid.s) {
                    ForEach(keys.indices, id: \.self) { index in
                        HStack {
                            Text(keys[index].label)
                            Spacer()
                            Text(keys[index].keys.map { PickerActionKey($0)?.glyph ?? $0 }.joined(separator: " / "))
                                .monospaced()
                        }
                    }
                }
                .pickerText(.body, grid)
            }
        }
        .padding(grid.edge)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(.regularMaterial)
    }
}
