import SwiftUI

struct PickerNoticeLine: View {
    let text: String
    let kind: PickerNoticeKind
    var actionTitle: String?
    var actionKey: String?
    var perform: () -> Void = {}
    var dismiss: (() -> Void)?
    var offersLogin = false
    let grid: PickerGrid

    var body: some View {
        HStack(spacing: grid.title - grid.edge - grid.icon) {
            Image(systemName: symbol)
                .symbolRenderingMode(.multicolor)
                .frame(width: grid.icon)
                .accessibilityHidden(true)
            Text(text)
                .lineLimit(1)
                .help(text)
                .frame(maxWidth: .infinity, alignment: .leading)
            if let actionTitle {
                PickerTextAction(actionTitle, grid: grid, key: actionKey, perform: perform)
                .focusable(false)
                .help(actionTitle)
                .accessibilityHint(actionKey ?? "")
                .layoutPriority(1)
            }
            if let dismiss {
                if offersLogin {
                    PickerTextAction(PickerWords.text(.loginOfferNotNow), grid: grid, perform: dismiss)
                        .focusable(false)
                        .accessibilityIdentifier("ibis.picker.login-offer.not-now")
                        .layoutPriority(1)
                } else {
                    let label = PickerWords.text(.cancel)
                    Button(action: dismiss) {
                        Label(label, systemImage: "xmark")
                            .labelStyle(.iconOnly)
                            .frame(width: 22 * grid.s, height: 22 * grid.s)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .focusable(false)
                    .help(label)
                }
            }
        }
        .pickerText(.quiet, grid)
        .padding(.leading, grid.edge)
        .padding(.trailing, grid.trailing)
        .frame(height: grid.status)
    }

    private var symbol: String {
        switch kind {
        case .problem: "exclamationmark.triangle.fill"
        case .removal, .resumedDraft: "arrow.uturn.backward"
        case .copy: "doc.on.clipboard"
        case .offer: "info.circle"
        case .tip: "lightbulb"
        }
    }
}
