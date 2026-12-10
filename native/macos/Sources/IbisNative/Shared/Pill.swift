import SwiftUI

/// The one pill: a count or a short tag in a capsule. A tint says what kind of
/// change it marks, and the words say it too; without one it sits on material.
struct Pill: View {
    let text: String
    var tint: Color?
    @Environment(\.pickerScale) private var picker

    var body: some View {
        let inset = picker?.pillInset ?? EdgeInsets(top: MacLayout.pillInset.height, leading: MacLayout.pillInset.width,
                                                     bottom: MacLayout.pillInset.height, trailing: MacLayout.pillInset.width)
        Text(text)
            .macTextStyle(.caption)
            .fontWeight(.medium)
            .monospacedDigit()
            .foregroundStyle(.primary)
            .padding(inset)
            .background(fill, in: Capsule())
    }

    private var fill: AnyShapeStyle {
        tint.map { AnyShapeStyle($0.opacity(MacLayout.tintOpacity)) } ?? AnyShapeStyle(.regularMaterial)
    }
}
