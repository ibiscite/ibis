import SwiftUI

/// A finding: what is wrong and where, with the one action that helps.
struct HomeFindingRow: View {
    @ObservedObject var store: HomeStore
    let index: Int
    let finding: HomeFinding
    let words: HomeWords
    var primary = false

    var body: some View {
        LabeledContent {
            if let action = finding.action, store.inlineReview(at: index) == nil {
                if primary {
                    HomeActionButton(store: store, action: action, finding: index, compact: false)
                        .buttonStyle(.borderedProminent)
                } else {
                    HomeActionButton(store: store, action: action, finding: index)
                }
            }
        } label: {
            Label {
                Text(finding.text).textSelection(.enabled)
                if case let .rename(after, before, _, _, _, _)? = finding.action?.target {
                    // The one change, before and after, as a two-line diff.
                    Text("− " + before).font(.callout.monospaced()).foregroundStyle(supportingInk)
                    Text("+ " + after).font(.callout.monospaced())
                }
                if let location = finding.location {
                    Text(location).foregroundStyle(supportingInk)
                }
            } icon: {
                Image(systemName: finding.kind == .retraction ? "exclamationmark.octagon.fill"
                                                                : "exclamationmark.triangle.fill")
                    .symbolRenderingMode(.multicolor)
                    .accessibilityHidden(true)
            }
        }
        if let review = store.inlineReview(at: index) {
            ReviewChangesView(store: store, review: review, words: ReviewChangesWords(words)).id(review.id)
        }
    }
}
