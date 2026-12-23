import AppKit
import SwiftUI

struct PickerSearchOptions: View {
    @Environment(\.pickerLayout) private var scale
    @ObservedObject var store: PickerStore
    let focus: FocusState<PickerControl?>.Binding

    var body: some View {
        HStack {
            ScrollView(.horizontal) {
                HStack {
                    ForEach(store.scopeSuggestions, id: \.query) { suggestion in
                        let complete = {
                            store.type(suggestion.query)
                            store.focusSearch()
                        }
                        Button(suggestion.label, action: complete)
                            .buttonStyle(.bordered)
                            .anchor(.recoveryAction(suggestion.label), if: ReviewState.requested != nil)
                            .pickerKeyboardFocus(activate: complete)
                            .focused(focus, equals: .completeScope(suggestion.query))
                    }
                    ForEach(store.scopeSuggestions.isEmpty ? store.screen?.filters ?? [] : [], id: \.start) { filter in
                        let label = PickerWords.text(.removeFilter, filter.label)
                        let remove: () -> Void = {
                            guard let query = store.state?.query else { return }
                            store.send(.removeFilter(query: query, start: filter.start))
                            store.focusSearch()
                        }
                        Button(action: remove) {
                            Label(filter.label, systemImage: "xmark.circle")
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
        }
        .controlSize(scale.chipControlSize)
        // The chips sit under the query they edit.
        .pickerTextColumn()
    }
}

/// The citation is its own surface. The delivery controls sit on the panel below it.
struct PickerShelfRegion: View {
    @Environment(\.pickerLayout) private var scale
    @State private var showProgress = false
    @ObservedObject var store: PickerStore
    let focus: FocusState<PickerControl?>.Binding
    let compact: Bool

    var body: some View {
        if store.practicing || store.showsFooter || store.engineNotice != nil {
            VStack(spacing: scale.spacing) {
                ForEach(PickerBand.allCases, id: \.self) { band in
                    switch band {
                    case .search, .results:
                        // The pinned field and scrolling list are outside this footer.
                        EmptyView()
                    case .shelf:
                        if store.showsCitationShelf { PickerCitationShelf(store: store, focus: focus) }
                    case .notice:
                        if let notice = store.engineNotice, !store.practicing {
                            if notice.kind == .tip {
                                PickerTipCard(notice: notice, store: store).anchor(.status)
                            } else {
                                PickerNoticeLine(notice: notice, store: store, focus: focus).pickerSurface()
                            }
                        }
                    case .actions:
                        if store.practicing {
                            PickerPracticeLine(store: store).pickerSurface()
                        } else if store.showsFooter {
                            actions.pickerSurface()
                        }
                    }
                }
            }
            .padding(.top, store.showsList ? scale.spacing : 0)
            .padding(.bottom, scale.rowInset)
        } else if store.inPalette {
            Color.clear.frame(height: scale.spacing).accessibilityHidden(true)
        }
    }

    private var actions: some View {
        let layout = compact ? AnyLayout(VStackLayout(alignment: .trailing, spacing: scale.tightSpacing))
                             : AnyLayout(HStackLayout(spacing: scale.spacing))
        return layout {
            format
            if store.keepOpen {
                // The pin shows the window stays open; it is a switch, so VoiceOver reads it as on,
                // and clicking it lets the window close again.
                Toggle(isOn: Binding(get: { store.keepOpen }, set: { store.keepOpen = $0 })) {
                    Label(store.title(.keepOpen), systemImage: "pin.fill").labelStyle(.iconOnly)
                }
                .toggleStyle(.button)
                .buttonStyle(.borderless)
                .help([store.title(.keepOpen), store.key(for: .keepOpen)?.glyph].compactMap { $0 }.joined(separator: "  "))
            }
            Color.clear.frame(height: compact && store.isReloading && showProgress ? scale.iconWidth : 0)
                .overlay(alignment: .trailing) {
                    if store.isReloading && showProgress {
                        ProgressView()
                            .controlSize(.small)
                            .accessibilityLabel(PickerWords.text(.reloading))
                            .anchor(.measure("reloadProgress"), if: ReviewState.requested != nil)
                    }
                }
                .task(id: store.isReloading) {
                    showProgress = false
                    guard store.isReloading else { return }
                    try? await Task.sleep(for: .milliseconds(250))
                    if !Task.isCancelled { showProgress = true }
                }
            Button(PickerWords.text(.commands), action: openCommands)
            .buttonStyle(.bordered)
            .pickerKeyboardFocus(enabled: store.canHoldFocus(.actions, focused: focus.wrappedValue),
                                 activate: openCommands)
            .focused(focus, equals: .actions)
            .help([store.title(.actions), store.key(for: .actions)?.glyph].compactMap { $0 }.joined(separator: "  "))
            .anchor(.actions)
            .pickerKeyHint(store.key(for: .actions), shown: store.numbers)
            if store.screen?.enterAction == .deliver {
                ViewThatFits(in: .horizontal) {
                    deliveryButton(store.deliveryTitle)
                    deliveryButton(store.deliveryShortTitle)
                }
                .pickerKeyboardFocus(enabled: store.canHoldFocus(.delivery, focused: focus.wrappedValue),
                                     activate: deliver)
                .focused(focus, equals: .delivery)
                .layoutPriority(Double(CollapseRole.content.rawValue))
                .anchor(.delivery)
                .pickerKeyHint(store.key(for: store.optionHeld ? .copy : .deliver), shown: store.numbers)
            }
        }
        .controlSize(scale.footerControlSize)
    }

    private func openCommands() { store.run(.actions) }

    private var format: some View {
        Button(action: store.openFormatMenu) {
            HStack(spacing: scale.tightSpacing) {
                Text(store.screen?.formatName ?? PickerWords.text(.format))
                    .lineLimit(compact ? nil : 1)
                Image(systemName: "chevron.up.chevron.down").macTextStyle(.caption)
                    .anchor(.formatDisclosure, if: ReviewState.requested != nil)
            }
        }
        .buttonStyle(.bordered)
        .disabled(!store.canRun(.format))
        .pickerKeyboardFocus(enabled: store.canHoldFocus(.format, focused: focus.wrappedValue),
                             activate: store.openFormatMenu)
        .focused(focus, equals: .format)
        .help([store.screen?.formatContext, store.key(for: .format)?.glyph].compactMap { $0 }.joined(separator: "  "))
        .accessibilityLabel(store.screen?.formatAccessibilityLabel ?? PickerWords.text(.format))
        .anchor(.format)
        .pickerKeyHint(store.key(for: .format), shown: store.numbers)
    }

    private var enabled: Bool {
        if store.choosingForHome { return store.settled && !store.citation.isEmpty }
        return store.canRun(store.optionHeld ? .copy : .deliver)
    }

    private func deliver() {
        guard enabled else { return }
        store.deliver(copyOnly: store.optionHeld)
    }

    @ViewBuilder private func deliveryButton(_ title: String) -> some View {
        let button = Button(action: deliver) {
            Text(title).fixedSize(horizontal: false, vertical: true)
        }
        .disabled(!enabled)
        .help([store.deliveryTitle, store.deliveryKey, store.key(for: .copy)?.glyph].compactMap { $0 }.joined(separator: "  "))
        .accessibilityLabel(store.deliveryTitle)
        // The footer's one primary: whatever Return does, paste or copy, in every state.
        button.buttonStyle(.borderedProminent).anchor(.systemButton, if: enabled && ReviewState.requested != nil)
    }
}
