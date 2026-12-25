import SwiftUI

struct IntakeReviewSheet: View {
    @ObservedObject var store: HomeStore
    let words: HomeWords
    @FocusState private var inputFocused: Bool
    @State private var attempted = false
    @State private var paths: [URL] = []
    /// Where the person changed what Ibis ticked.
    @State private var titles: [Int: String] = [:]
    @State private var ticks: [Int: Bool] = [:]

    private func ticked(_ row: IntakeRow, _ i: Int) -> Bool {
        switch row.state {
        case .selected: ticks[i] ?? true
        case .available: ticks[i] ?? false
        case .blocked: false
        }
    }

    private func candidate(_ row: IntakeRow, _ i: Int) -> some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
            Toggle(row.title, isOn: Binding(
                get: { ticked(row, i) },
                set: { ticks[i] = $0 }
            )).toggleStyle(.checkbox).disabled(row.state == .blocked)
            Text(row.reason).foregroundStyle(.secondary)
            if let item = row.existing {
                Button(words.openReference) {
                    store.addingReference = false
                    store.openReference(item)
                }
            }
            if let prompt = row.titlePrompt {
                TextField(prompt, text: Binding(
                    get: { titles[i] ?? "" },
                    set: { titles[i] = $0 }
                ))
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

    private func picks(_ review: IntakeReview) -> [UInt64] {
        review.rows.indices.filter { ticked(review.rows[$0], $0) }.map(UInt64.init)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
            Text(words.addReference).font(.headline)
            Group {
                if let review = store.intake {
                    if let message = review.message { Text(message) }
                    if let lookUp = review.lookUp {
                        Button(lookUp) {
                            attempted = true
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
            if attempted, let message = store.messages[.library] { Text(message) }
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
                    let selected = picks(review)
                    let pending = selected.filter { review.rows[Int($0)].titlePrompt != nil }
                    Button(pending.isEmpty ? review.save : words.reviewIntake) {
                        attempted = true
                        if pending.isEmpty {
                            store.changeLibrary(.saveIntake(picks: selected, revision: review.revision))
                        } else {
                            store.changeLibrary(.reviewTitles(picks: selected, revision: review.revision,
                                titles: selected.map { titles[Int($0)] ?? "" }))
                        }
                    }.keyboardShortcut(.defaultAction).disabled(store.busy || selected.isEmpty || pending.contains {
                        (titles[Int($0)] ?? "").trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                    })
                } else {
                    Button(words.reviewIntake) {
                        attempted = true
                        store.changeLibrary(.readIntake(paths: paths.map(\.path), text: store.referenceInput))
                    }
                    .keyboardShortcut(.defaultAction)
                    .disabled(store.busy || paths.isEmpty && store.referenceInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    .anchor(.systemButton, if: ReviewState.requested != nil)
                }
            }
        }
        .onChange(of: store.intake?.revision) { _, _ in ticks = [:]; titles = [:] }
        .defaultFocus($inputFocused, true)
        .padding(DesignTokens.gapSection)
        .frame(width: MacLayout.sheetSize.width)
        .onPreferenceChange(AnchorFrames.self) { store.reviewSheet = $0 }
        .interactiveDismissDisabled(store.busy)
    }
}
