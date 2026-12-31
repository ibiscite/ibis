import SwiftUI

/// A finding: what is wrong and where, with the one action that helps.
struct HomeFindingRow: View {
    @ObservedObject var store: HomeStore
    let index: Int
    let finding: HomeFinding
    var primary = false

    var body: some View {
        let review = store.inlineReview(at: index)
        if let action = finding.action, review == nil {
            LabeledContent {
                let button = HomeActionButton(store: store, action: action, finding: index)
                if primary { button.primaryActionStyle() } else { button }
            } label: { details }
        } else { details }
        if let review {
            ReviewChangesView(store: store, review: review).id(review.id)
        }
    }

    private var details: some View {
        HStack(alignment: .firstTextBaseline, spacing: DesignTokens.gapRelated) {
            Image(systemName: finding.kind == .newWork ? "doc.text" : finding.kind == .retraction
                  ? "exclamationmark.octagon.fill" : "exclamationmark.triangle.fill")
                .symbolRenderingMode(.multicolor)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                Text(finding.text).textSelection(.enabled)
                if let line = finding.action?.line {
                    VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                        Text("− " + line.before).foregroundStyle(supportingInk)
                        Text("+ " + line.after).fontWeight(.medium)
                    }
                    .font(.callout.monospaced())
                    .textSelection(.enabled)
                }
                if let location = finding.location {
                    Text(location).macTextStyle(.callout).foregroundStyle(supportingInk)
                }
            }
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.vertical, DesignTokens.gapTight)
    }
}
