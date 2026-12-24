import SwiftUI

struct IntakeReviewSheet: View {
    @ObservedObject var store: HomeStore
    let words: HomeWords
    @FocusState private var inputFocused: Bool
    @State private var paths: [URL] = []
    /// Where the person changed what Ibis ticked.
    @State private var ticks: [Int: Bool] = [:]
    @State private var choices: [Int: Int] = [:]

    private func ticked(_ row: IntakeRow, _ i: Int) -> Bool {
        switch row.state {
        case .selected: ticks[i] ?? true
        case .available: ticks[i] ?? false
        case .unreadable: false
        }
    }

    private func menu(_ options: [IntakeOption], index: Binding<Int>, label: String) -> some View {
        Picker(label, selection: index) {
            ForEach(options.indices, id: \.self) { i in
                Text(options[i].label).tag(i)
            }
        }.labelsHidden()
    }

    private func candidate(_ row: IntakeRow, _ i: Int) -> some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
            Toggle(row.title, isOn: Binding(
                get: { ticked(row, i) },
                set: { ticks[i] = $0 }
            )).toggleStyle(.checkbox).disabled(row.state == .unreadable)
            Text(row.reason).foregroundStyle(.secondary)
            if !row.choices.isEmpty {
                menu(row.choices, index: Binding(get: { choices[i] ?? 0 }, set: { choices[i] = $0 }), label: row.reason)
            }
            if !row.details.isEmpty {
                DisclosureGroup(words.reviewIntake) {
                    ForEach(row.details.indices, id: \.self) { index in
                        let detail = row.details[index]
                        LabeledContent(detail.label, value: detail.value)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
            }
        }
    }

    private func picks(_ review: IntakeReview) -> [IntakePick] {
        review.rows.indices.compactMap { i in
            let row = review.rows[i]
            guard ticked(row, i) else { return nil }
            return IntakePick(choice: row.choices.isEmpty ? nil : row.choices[choices[i, default: 0]].choice,
                              index: UInt64(i))
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
            Text(words.addReference).font(.headline)
            Group {
                if let review = store.intake {
                    if let message = review.message { Text(message) }
                    if let lookUp = review.lookUp {
                        Button(lookUp) {
                            store.changeLibrary(.lookUpIntake(picks: picks(review), revision: review.revision))
                        }
                    }
                    // A form draws every row at once, and a file can hold thousands.
                    ScrollView {
                        LazyVStack(alignment: .leading, spacing: DesignTokens.gapGroup) {
                            ForEach(review.rows.indices, id: \.self) { i in
                                if i > 0 { Divider() }
                                candidate(review.rows[i], i)
                            }
                        }.padding(DesignTokens.gapGroup)
                    }.frame(minHeight: 260, idealHeight: 440)
                } else {
                    TextField(words.referenceInput, text: $store.referenceInput, axis: .vertical)
                        .lineLimit(3...8).focused($inputFocused)
                    if let library = store.library {
                        Button(library.words.importFiles) {
                            store.chooseIntakeFiles { paths = $0 }
                        }
                        if !paths.isEmpty {
                            Text(paths.map(\.lastPathComponent).joined(separator: ", ")).lineLimit(3)
                        }
                    }
                }
            }.disabled(store.busy)
            if let message = store.messages[.library] { Text(message) }
            HStack {
                if store.busy { ProgressView().controlSize(.small) }
                Spacer()
                // The same button stops a long read, then closes the review.
                Button(words.cancel) {
                    if store.busy { store.cancel() } else { store.addingReference = false }
                }
                .keyboardShortcut(.cancelAction)
                .disabled(store.busy && store.job?.cancellable == false)
                if let review = store.intake {
                    Button(review.save) {
                        store.changeLibrary(.saveIntake(picks: picks(review), revision: review.revision))
                    }.keyboardShortcut(.defaultAction).disabled(store.busy || picks(review).isEmpty)
                } else {
                    Button(words.reviewIntake) {
                        store.changeLibrary(.readIntake(paths: paths.map(\.path), target: nil, text: store.referenceInput))
                    }
                    .keyboardShortcut(.defaultAction)
                    .disabled(store.busy || paths.isEmpty && store.referenceInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    .anchor(.systemButton, if: ReviewState.requested != nil)
                }
            }
        }
        .defaultFocus($inputFocused, true)
        .padding(DesignTokens.gapSection)
        .frame(width: MacLayout.sheetSize.width)
        .onPreferenceChange(AnchorFrames.self) { store.reviewSheet = $0 }
        .interactiveDismissDisabled(store.busy)
    }
}
