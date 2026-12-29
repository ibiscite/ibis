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
                            store.completeScope(suggestion.query)
                        }
                        Button(suggestion.label, action: complete)
                            .buttonStyle(.bordered)
                            .anchor(.recoveryAction(suggestion.label), if: ReviewState.requested != nil)
                            .pickerKeyboardFocus(activate: complete)
                            .focused(focus, equals: .completeScope(suggestion.query))
                    }
                    ForEach(store.screen?.filters ?? [], id: \.start) { filter in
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
                        .accessibilityLabel(filter.remove)
                        .help(filter.remove)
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
        if store.practicing || store.showsFooter || store.hasNotice {
            VStack(spacing: scale.spacing) {
                ForEach(PickerFooterBand.allCases, id: \.self) { band in
                    switch band {
                    case .notice:
                        // One message at a time: a failure here first, then the engine's again.
                        if let problem = store.clientProblem {
                            PickerProblemLine(problem: problem, store: store, focus: focus).pickerSurface()
                        } else if let notice = store.engineNotice, !store.practicing {
                            PickerNoticeLine(notice: notice, store: store, focus: focus)
                                .pickerSurface(notice.kind == .tip ? .card : .bare)
                        }
                    case .citation:
                        if let line = store.screen?.lookupLine {
                            Text(line).fixedSize(horizontal: false, vertical: true)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .pickerSurface()
                        } else if store.showsCitationShelf {
                            PickerCitationShelf(store: store, focus: focus)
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
            Button(action: openCommands) {
                HStack(spacing: scale.tightSpacing) {
                    Text(PickerWords.text(.commands)).fixedSize()
                    PickerKeycap(glyph: store.key(for: .actions)?.glyph ?? "⌘K")
                }
            }
            .buttonStyle(.bordered)
            // A long name beside it never squeezes it.
            .fixedSize()
            .pickerKeyboardFocus(enabled: store.canHoldFocus(.actions, focused: focus.wrappedValue),
                                 activate: openCommands)
            .focused(focus, equals: .actions)
            .help([store.title(.actions), store.key(for: .actions)?.glyph].compactMap { $0 }.joined(separator: "  "))
            .anchor(.actions)
            if store.screen?.lookupLine != nil, let lookup = store.action(.lookupOnline) {
                Button(lookup.shortLabel) { store.deliver(runAction: true) }
                    .buttonStyle(.borderedProminent)
                    .pickerKeyboardFocus(enabled: store.canHoldFocus(.lookup, focused: focus.wrappedValue)) {
                        store.deliver(runAction: true)
                    }
                    .focused(focus, equals: .lookup)
                    .accessibilityHint(store.screen?.lookupLine ?? "")
                    .anchor(.delivery)
            } else if store.screen?.enterAction == .deliver {
                ViewThatFits(in: .horizontal) {
                    deliveryButton(store.deliveryTitle)
                    deliveryButton(store.deliveryShortTitle)
                }
                .pickerKeyboardFocus(enabled: store.canHoldFocus(.delivery, focused: focus.wrappedValue),
                                     activate: deliver)
                .focused(focus, equals: .delivery)
                .layoutPriority(Double(CollapseRole.content.rawValue))
                .anchor(.delivery)
            }
        }
        .controlSize(scale.footerControlSize)
    }

    private func openCommands() { store.run(.actions) }

    private var format: some View {
        Button(action: store.openFormatMenu) {
            HStack(spacing: scale.tightSpacing) {
                // As high as its neighbours, which show their key.
                PickerKeycap(glyph: "F").hidden().frame(width: 0).padding(.trailing, -scale.tightSpacing)
                Text(store.screen?.formatName ?? PickerWords.text(.format))
                    .lineLimit(compact ? nil : 1)
                Image(systemName: "chevron.up.chevron.down").macTextStyle(.caption)
                    .anchor(.formatDisclosure, if: ReviewState.requested != nil)
            }
        }
        .buttonStyle(.bordered)
        .pickerKeyHint(store.key(for: .format), shown: store.numbers)
        .disabled(!store.canRun(.format))
        .pickerKeyboardFocus(enabled: store.canHoldFocus(.format, focused: focus.wrappedValue),
                             activate: store.openFormatMenu)
        .focused(focus, equals: .format)
        .help([store.screen?.formatContext, store.key(for: .format)?.glyph].compactMap { $0 }.joined(separator: "  "))
        .accessibilityLabel(store.screen?.formatAccessibilityLabel ?? PickerWords.text(.format))
        .anchor(.format)
    }

    private var enabled: Bool {
        if store.choosingForHome { return store.settled && !store.citation.isEmpty }
        return store.canRun(.deliver)
    }

    private func deliver() {
        guard enabled else { return }
        store.deliver()
    }

    @ViewBuilder private func deliveryButton(_ title: String) -> some View {
        let button = Button(action: deliver) {
            HStack(spacing: scale.tightSpacing) {
                Text(title).fixedSize(horizontal: false, vertical: true)
                PickerKeycap(glyph: "↩", selected: true)
            }
        }
        .disabled(!enabled)
        .help([store.deliveryTitle, store.deliveryKey, store.key(for: .copy)?.glyph].compactMap { $0 }.joined(separator: "  "))
        .accessibilityLabel(store.deliveryTitle)
        // The footer's one primary: whatever Return does, paste or copy, in every state.
        button.buttonStyle(.borderedProminent).anchor(.systemButton, if: enabled && ReviewState.requested != nil)
    }
}
