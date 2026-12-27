import SwiftUI

/// Keep one sheet and stable row ids as the engine returns each new selection.
struct MergeReviewSheet: View {
    @ObservedObject var store: HomeStore
    @FocusState private var focused: UInt64?
    @State private var toggled: UInt64?

    var body: some View {
        if let review = store.merge {
            VStack(alignment: .leading, spacing: DesignTokens.gapGroup) {
                Text(review.heading).font(.headline).textSelection(.enabled)
                if let message = store.messages[.library] ?? review.message {
                    Text(message).textSelection(.enabled)
                }
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
                        ForEach(review.clashes.indices, id: \.self) { index in
                            let pair = review.clashes[index]
                            VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
                                Text(pair.heading).font(.headline)
                                Text(pair.ours)
                                Text(pair.theirs)
                            }
                            .accessibilityElement(children: .combine)
                        }
                        ForEach(review.notes.indices, id: \.self) { index in
                            Text(review.notes[index]).foregroundStyle(.secondary)
                        }
                        ForEach(review.places.indices, id: \.self) { index in
                            let place = review.places[index]
                            VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
                                Text(place.location).font(.headline)
                                Text(place.before).foregroundStyle(.secondary)
                                Text(place.after)
                            }
                            .textSelection(.enabled)
                            .accessibilityElement(children: .combine)
                        }
                        ForEach(review.lines, id: \.id) { line in
                            Toggle(isOn: Binding(get: { line.taken }, set: { _ in
                                toggled = line.id
                                store.toggleMerge(line, revision: review.revision)
                            })) {
                                Text(line.label).fixedSize(horizontal: false, vertical: true)
                            }
                            .toggleStyle(.checkbox)
                            .accessibilityLabel(Text(line.label))
                            .focused($focused, equals: line.id)
                            .disabled(!line.enabled)
                            if let details = line.details {
                                DisclosureGroup(isExpanded: Binding(get: { !details.isEmpty }, set: { open in
                                    guard open == details.isEmpty else { return }
                                    store.changeLibrary(.mergeDetails(id: line.id, revision: review.revision))
                                })) {
                                    ForEach(details.indices, id: \.self) { index in
                                        Text(details[index]).textSelection(.enabled)
                                    }
                                } label: {
                                    Text(review.detailsLabel)
                                        .accessibilityLabel(Text(review.detailsLabel + " " + line.label))
                                }
                                .foregroundStyle(.secondary)
                            }
                        }
                        ForEach(review.onlyYours.indices, id: \.self) { index in
                            Text(review.onlyYours[index]).foregroundStyle(.secondary)
                        }
                        if let formatting = review.formatting {
                            Text(formatting).font(.callout).foregroundStyle(.secondary)
                        }
                    }
                    .padding(DesignTokens.gapRelated)
                }
                .id(review.back != nil)
                .defaultFocus($focused, review.lines.first(where: \.enabled)?.id)
                .onChange(of: store.busy) { _, busy in
                    if !busy, let toggled {
                        focused = toggled
                        self.toggled = nil
                    }
                }
                .disabled(store.busy)
                .frame(minHeight: 260, idealHeight: 440)
                HStack {
                    if let title = review.chooseText {
                        Button(title) {
                            store.chooseMergeFile(extensions: review.textExtensions, revision: review.revision)
                        }.disabled(store.busy)
                    }
                    if let title = review.back {
                        Button(title) {
                            store.changeLibrary(.previewMergeText(path: nil, revision: review.revision))
                        }.disabled(store.busy)
                    }
                    if store.busy { ProgressView().controlSize(.small) }
                    Spacer()
                    Button(review.cancel) {
                        if store.busy { store.cancel() } else { store.showingMerge = false }
                    }
                    .keyboardShortcut(.cancelAction)
                    .disabled(store.busy && store.job?.cancellable != true)
                    Button(review.apply) { store.applyMerge(review) }
                        .keyboardShortcut(.defaultAction)
                        .disabled(store.busy || !review.canApply)
                }
            }
            .padding(DesignTokens.gapSection)
            .frame(width: MacLayout.sheetSize.width)
            .interactiveDismissDisabled(store.busy)
        }
    }
}
