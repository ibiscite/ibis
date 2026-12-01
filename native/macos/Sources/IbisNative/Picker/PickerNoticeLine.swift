import SwiftUI

struct PickerNoticeLine: View {
    let text: String
    let kind: PickerNoticeKind
    var notice: PickerNotice?
    @ObservedObject var store: PickerStore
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
            if notice != nil {
                ForEach(store.noticeCommands.filter(store.canRun), id: \.self) { command in
                    if command == .dismissNotice, notice?.prompt == .openAtLogin {
                        action(command).accessibilityIdentifier("ibis.picker.login-offer.not-now")
                    } else {
                        action(command)
                    }
                }
            }
        }
        .pickerText(.quiet, grid)
        .padding(.leading, grid.edge)
        .padding(.trailing, grid.trailing)
        .frame(height: grid.status)
    }

    private func action(_ command: PickerCommand) -> some View {
        let title = store.title(command)
        return PickerTextAction(title, grid: grid, key: command.keyGlyph) {
            store.run(command)
        }
        .pickerKeyboardFocus()
        .help(title)
        .accessibilityHint(command.keyGlyph ?? "")
        .layoutPriority(1)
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
