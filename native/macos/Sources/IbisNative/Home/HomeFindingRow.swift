import SwiftUI

/// A finding: what is wrong and where, with the one action that helps.
struct HomeFindingRow: View {
    @ObservedObject var store: HomeStore
    /// Its place in the section's report; none for a line of the overview.
    var index: Int?
    let finding: HomeFinding
    let words: HomeWords
    var primary = false

    private var review: HomeStore.ChangeReview? { index.flatMap { store.inlineReview(at: $0) } }

    var body: some View {
        LabeledContent {
            HStack {
                if let action = finding.action, review == nil {
                    if primary {
                        HomeActionButton(store: store, action: action, finding: index)
                            .buttonStyle(.borderedProminent)
                    } else {
                        HomeActionButton(store: store, action: action, finding: index)
                    }
                }
                if let leave = finding.leave {
                    HomeActionButton(store: store, action: leave)
                }
            }
        } label: {
            Label {
                Text(finding.text).textSelection(.enabled)
                if let line = finding.action?.line {
                    // The one change, before and after, as a two-line diff.
                    Text("− " + line.before).font(.callout.monospaced()).foregroundStyle(supportingInk)
                    Text("+ " + line.after).font(.callout.monospaced())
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
        if let review {
            ReviewChangesView(store: store, review: review, words: ReviewChangesWords(words)).id(review.id)
        }
    }
}
