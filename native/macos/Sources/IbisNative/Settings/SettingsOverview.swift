import SwiftUI

/// A read-only summary that routes to the same controls as Settings search.
struct SettingsOverview: View {
    let shortcut: String
    let paste: String?
    let library: String?
    let appearance: String?
    let reveal: (SettingsSearchRow) -> Void

    var body: some View {
        Section {
            destination(.shortcut, detail: paste.map { "\(shortcut) · \($0)" } ?? shortcut)
            destination(.library, detail: library)
            destination(.appearance, detail: appearance)
        }
    }

    private func destination(_ row: SettingsSearchRow, detail: String?) -> some View {
        let title = row.pane.title
        return Button { reveal(row) } label: {
            HStack(spacing: 12) {
                SettingsPaneIcon(pane: row.pane)
                    .foregroundStyle(Color.accentColor)
                VStack(alignment: .leading, spacing: 3) {
                    Text(title).fontWeight(.medium)
                    if let detail {
                        Text(detail)
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                    }
                }
                Spacer(minLength: 8)
                Image(systemName: "chevron.forward")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.tertiary)
                    .accessibilityHidden(true)
            }
            .padding(.vertical, 4)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text(title))
        .accessibilityValue(Text(detail ?? ""))
    }
}
