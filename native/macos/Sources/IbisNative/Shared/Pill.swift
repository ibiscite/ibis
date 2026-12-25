import SwiftUI

/// The one pill: a count or a short tag in a capsule. A tint says what kind of
/// change it marks, and the words say it too; without one it sits on material.
struct Pill: View {
    let text: String
    var tint: Color?
    @Environment(\.pickerScale) private var picker

    var body: some View {
        Text(text)
            .macTextStyle(.caption)
            .fontWeight(.medium)
            .monospacedDigit()
            .foregroundStyle(.primary)
            .padding(.horizontal, picker?.tightSpacing ?? DesignTokens.gapTight)
            .background(fill, in: Capsule())
    }

    private var fill: AnyShapeStyle {
        tint.map { AnyShapeStyle($0.opacity(MacLayout.tintOpacity)) } ?? AnyShapeStyle(.regularMaterial)
    }
}
