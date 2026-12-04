import CIbisNative
import SwiftUI

struct PickerLibraryChooser {
    /// The delivery promised by the first Return. A source-mark click only updates the preview.
    struct Delivery {
        let copyOnly: Bool
        let shown: IbisDelivery?
    }

    let choice: LibraryChoice
    let delivery: Delivery?
    var selected: String?
    var submitting = false

    var options: [String] {
        choice.candidates.filter(\.canCite).map(\.candidate.recordId)
    }

    mutating func move(_ step: Int) {
        let options = options
        guard !submitting, !options.isEmpty else { return }
        let index = selected.flatMap { options.firstIndex(of: $0) }
        let next = index.map { min(max(0, $0 + step), options.count - 1) } ?? (step < 0 ? options.count - 1 : 0)
        selected = options[next]
    }
}

extension CandidateOutput {
    var canCite: Bool { text?.isEmpty == false && refusal == nil }
}

struct PickerLibraryChooserView: View {
    @ObservedObject var store: PickerStore
    let chooser: PickerLibraryChooser
    let grid: PickerGrid
    @FocusState private var listFocused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(PickerWords.text(.chooseLibrary))
                .pickerText(.panelTitle, grid)
                .padding(.horizontal, grid.edge)
                .frame(height: grid.heading)
                .accessibilityAddTraits(.isHeader)
            ScrollViewReader { scroll in
                List(selection: Binding(get: { store.libraryChooser?.selected }, set: store.selectLibrary)) {
                    ForEach(chooser.choice.candidates, id: \.candidate.recordId) { output in
                        VStack(alignment: .leading, spacing: 2 * grid.s) {
                            Text(verbatim: output.candidate.sourceLabel).font(grid.textFont(.title))
                            if let preview = output.text {
                                Text(verbatim: preview).font(grid.textFont(.citation))
                            } else {
                                Text(PickerWords.text(.requestFailed)).font(grid.textFont(.quiet))
                            }
                        }
                        .foregroundStyle(output.canCite ? .primary : .secondary)
                        .frame(maxWidth: .infinity, minHeight: grid.row(store.density), alignment: .leading)
                        .listRowInsets(EdgeInsets(top: 0, leading: grid.edge, bottom: 0, trailing: grid.trailing))
                        .accessibilityElement(children: .combine)
                        .selectionDisabled(!output.canCite)
                        .tag(output.candidate.recordId)
                        .id(output.candidate.recordId)
                    }
                }
                .listStyle(.plain)
                .scrollContentBackground(.hidden)
                .accessibilityLabel(PickerWords.text(.chooseLibrary))
                .focused($listFocused)
                .onAppear { listFocused = true }
                .onChange(of: chooser.selected) { _, selected in
                    if let selected { scroll.scrollTo(selected) }
                }
            }
        }
    }
}

struct PickerLibraryChooserFooter: View {
    @ObservedObject var store: PickerStore
    let chooser: PickerLibraryChooser
    let grid: PickerGrid

    var body: some View {
        HStack {
            Spacer()
            Button(PickerWords.text(.cancel), action: store.cancelLibraryChooser)
                .buttonStyle(.bordered)
                .pickerKeyboardFocus(activate: store.cancelLibraryChooser)
            Button(store.libraryConfirmationTitle(chooser), action: store.confirmLibraryChoice)
                .buttonStyle(.borderedProminent)
                .pickerKeyboardFocus(enabled: chooser.selected != nil && !chooser.submitting,
                                     activate: store.confirmLibraryChoice)
                .disabled(chooser.selected == nil || chooser.submitting)
        }
        .controlSize(grid.controlSize)
        .padding(.horizontal, grid.edge)
        .frame(height: grid.footer)
    }
}
