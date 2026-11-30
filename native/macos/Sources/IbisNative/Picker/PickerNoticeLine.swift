import SwiftUI

struct PickerNoticeLine: View {
    let notice: PickerNotice
    let actionTitle: String?
    let perform: () -> Void
    let dismiss: () -> Void
    let grid: PickerGrid

    var body: some View {
        HStack(spacing: grid.title - grid.edge - grid.icon) {
            Image(systemName: symbol)
                .symbolRenderingMode(.multicolor)
                .foregroundStyle(.secondary)
                .frame(width: grid.icon)
                .accessibilityHidden(true)
            Text(notice.text)
                .foregroundStyle(.secondary)
                .lineLimit(1)
                .help(notice.text)
                .frame(maxWidth: .infinity, alignment: .leading)
            if let actionTitle {
                Button(action: perform) { Text(actionTitle).lineLimit(1) }
                    .buttonStyle(.link)
                    .focusable(false)
                    .help(actionTitle)
                    .layoutPriority(1)
            }
            if notice.dismissible, notice.prompt == .openAtLogin {
                Button(PickerWords.text(.loginOfferNotNow), action: dismiss)
                    .buttonStyle(.link)
                    .focusable(false)
                    .accessibilityIdentifier("ibis.picker.login-offer.not-now")
                    .layoutPriority(1)
            } else if notice.dismissible {
                let label = PickerWords.text(.cancel)
                Button(action: dismiss) {
                    Label(label, systemImage: "xmark")
                        .labelStyle(.iconOnly)
                        .frame(width: 22 * grid.s, height: 22 * grid.s)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
                .focusable(false)
                .help(label)
            }
        }
        .font(grid.font(12))
        .padding(.leading, grid.edge)
        .padding(.trailing, grid.trailing)
        .frame(height: grid.status)
    }

    private var symbol: String {
        switch notice.kind {
        case .problem: "exclamationmark.triangle.fill"
        case .removal: "arrow.uturn.backward"
        case .copy: "doc.on.clipboard"
        case .resumedDraft: "arrow.uturn.backward"
        case .offer: "info.circle"
        case .tip: "lightbulb"
        }
    }
}
