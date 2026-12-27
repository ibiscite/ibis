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

    @Environment(\.dynamicTypeSize) private var size
    @State private var inspected: Int?

    private func candidate(_ row: IntakeRow, _ i: Int) -> some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
            if !row.heading.isEmpty {
                Text(row.heading).macTextStyle(.headline).accessibilityAddTraits(.isHeader)
            }
            HStack(alignment: .firstTextBaseline) {
                Toggle(row.title, isOn: Binding(
                    get: { ticked(row, i) },
                    set: { ticks[i] = $0; inspected = i }
                ))
                .labelsHidden().toggleStyle(.checkbox).disabled(row.state == .blocked)
                Text(row.title).lineLimit(2)
            }
            if !row.reason.isEmpty {
                Text(row.reason).macTextStyle(.callout).foregroundStyle(.secondary)
            }
        }
        .frame(maxWidth: .infinity, minHeight: 36, alignment: .leading)
    }

    private func properties(_ fields: [RecordProperty]) -> some View {
        ForEach(fields.indices, id: \.self) { index in
            let field = fields[index]
            LabeledContent(field.label, value: field.value)
        }
        .textSelection(.enabled)
    }

    private func comparison(_ review: IntakeReview, _ i: Int) -> some View {
        let row = review.rows[i]
        return Form {
            if review.rows.count == 1 { candidate(row, i) }
            if let prompt = row.titlePrompt {
                TextField(prompt, text: Binding(
                    get: { titles[i] ?? row.draft },
                    set: { titles[i] = $0 }
                ))
            }
            if let item = row.existing {
                Section(words.library) {
                    properties(row.comparison)
                    Button(words.openReference) { store.openReference(item) }
                }
            }
            if !row.details.isEmpty {
                Section(review.incoming) { properties(row.details) }
            }
        }
        .formStyle(.grouped)
    }

    private func papers(_ review: IntakeReview) -> some View {
        GeometryReader { space in
            let multiple = review.rows.count > 1
            let narrow = multiple && MacLayout.needsBack(space.size.width, large: size > .large)
            HStack(spacing: 0) {
                if multiple && (!narrow || inspected == nil) {
                    List(selection: $inspected) {
                        ForEach(review.rows.indices, id: \.self) { i in
                            candidate(review.rows[i], i).tag(i)
                        }
                    }
                    .onKeyPress(.space) {
                        guard let i = inspected, review.rows[i].state != .blocked else { return .ignored }
                        ticks[i] = !ticked(review.rows[i], i)
                        return .handled
                    }
                    if !narrow { Divider() }
                }
                if let i = inspected ?? (narrow ? nil : 0), review.rows.indices.contains(i) {
                    VStack(alignment: .leading) {
                        if narrow, let back = store.library?.words.back {
                            Button(back, systemImage: "chevron.backward") { inspected = nil }
                        }
                        comparison(review, i).id(i)
                    }.frame(width: multiple && !narrow ? MacLayout.homeDetailsMinimum : nil)
                }
            }
        }
    }

    private func picks(_ review: IntakeReview) -> [UInt64] {
        review.rows.indices.filter { ticked(review.rows[$0], $0) }.map(UInt64.init)
    }

    var body: some View {
        let selected = store.intake.map(picks) ?? []
        let drafts = store.intake?.rows.enumerated().map { titles[$0.offset] ?? $0.element.draft } ?? []
        let count = store.intake.map { review in
            selected.reduce(UInt64(0)) { $0 + review.rows[Int($1)].weight }
        } ?? 0
        VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
            HStack {
                Text(words.addReference).macTextStyle(.headline)
                Spacer()
                Text(store.intake?.save ?? store.overview?.name ?? "").macTextStyle(.headline).lineLimit(2)
            }
            Group {
                if let review = store.intake {
                    if let message = review.message { Text(message) }
                    if let lookUp = review.lookUp {
                        Button(lookUp) {
                            attempted = true
                            store.changeLibrary(.lookUpIntake(picks: selected, revision: review.revision, titles: drafts))
                        }
                    }
                    papers(review)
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
            if let review = store.intake, count > review.limit {
                Text(review.limitMessage)
            }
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
                    let pending = selected.filter { review.rows[Int($0)].titlePrompt != nil }
                    let save = count == 0 ? words.addReference : review.saveCount.replacingOccurrences(of: "%n", with: String(count))
                    Button(pending.isEmpty ? save : words.reviewIntake) {
                        attempted = true
                        if pending.isEmpty {
                            store.changeLibrary(.saveIntake(picks: selected, revision: review.revision))
                        } else {
                            store.changeLibrary(.reviewTitles(picks: selected, revision: review.revision,
                                titles: selected.map { drafts[Int($0)] }))
                        }
                    }.keyboardShortcut(.defaultAction).disabled(store.busy || count == 0 || count > review.limit || pending.contains {
                        (drafts[Int($0)]).trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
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
        .defaultFocus($inputFocused, true)
        .padding(DesignTokens.gapSection)
        .frame(width: min(712, (store.window?.contentLayoutRect.width ?? 744) - 32),
               height: store.intake == nil ? nil : min(480, (store.window?.contentLayoutRect.height ?? 512) - 32))
        .onPreferenceChange(AnchorFrames.self) { store.reviewSheet = $0 }
        .interactiveDismissDisabled(store.busy)
    }
}
