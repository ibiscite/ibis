import SwiftUI

/// What every Demo scene stands on: the plain page behind documents.
struct DemoBackdrop: View {
    var body: some View {
        Color(nsColor: .underPageBackgroundColor).ignoresSafeArea()
    }
}

/// A scene's card: the document's own surface, rounded, with a hairline edge
/// and a soft lift off the backdrop.
struct DemoPaper: ViewModifier {
    func body(content: Content) -> some View {
        content
            .background(Color(nsColor: .textBackgroundColor))
            .clipShape(.rect(cornerRadius: DesignTokens.gapGroup))
            .overlay {
                RoundedRectangle(cornerRadius: DesignTokens.gapGroup).strokeBorder(.separator)
                    .allowsHitTesting(false)
            }
            .shadow(color: .black.opacity(0.08), radius: DesignTokens.gapGroup, y: DesignTokens.gapTight / 2)
    }
}

/// The top of every card: a mark, what the card holds, and one trailing
/// detail, such as the editor's citation syntax or the scene's button.
struct DemoCardHeader<Mark: View, Trailing: View>: View {
    let title: String
    let scale: CGFloat
    @ViewBuilder let mark: Mark
    @ViewBuilder let trailing: Trailing

    var body: some View {
        HStack(spacing: DesignTokens.gapGroup) {
            mark
                .frame(width: MacLayout.iconWidth * scale, height: MacLayout.iconWidth * scale)
                .foregroundStyle(supportingInk)
                .accessibilityHidden(true)
            Text(title).fontWeight(.semibold).lineLimit(1)
                .accessibilityAddTraits(.isHeader)
            Spacer(minLength: DesignTokens.gapRelated)
            trailing
        }
        .padding(.horizontal, DesignTokens.gapPage)
        .frame(minHeight: MacLayout.settingsRowHeight * scale)
        .background(Color(nsColor: .windowBackgroundColor))
    }
}

extension DemoCardHeader where Trailing == EmptyView {
    init(title: String, scale: CGFloat, @ViewBuilder mark: () -> Mark) {
        self.init(title: title, scale: scale, mark: mark, trailing: { EmptyView() })
    }
}

/// A symbol drawn at a card header's mark size.
struct DemoSymbol: View {
    let name: String

    var body: some View {
        Image(systemName: name).resizable().scaledToFit().symbolRenderingMode(.hierarchical)
    }
}
