import SwiftUI

struct PickerNoticeLine: View {
    let text: String
    let kind: PickerNoticeKind
    var notice: PickerNotice?
    @ObservedObject var store: PickerStore
    let grid: PickerGrid
    let focus: FocusState<PickerControl?>.Binding

    var body: some View {
        HStack(spacing: grid.title - grid.edge - grid.icon) {
            Image(systemName: symbol)
                .symbolRenderingMode(.multicolor)
                .frame(width: grid.icon)
                .accessibilityHidden(true)
            Text(text)
                .pickerText(.quiet, grid)
                .lineLimit(1)
                .help(text)
                .frame(maxWidth: .infinity, alignment: .leading)
            if notice != nil {
                ForEach(store.noticeCommands.filter { store.canHoldFocus(.notice($0), focused: nil) }, id: \.self) { command in
                    if command == .dismissNotice, notice?.prompt == .openAtLogin {
                        action(command).accessibilityIdentifier("ibis.picker.login-offer.not-now")
                    } else {
                        action(command)
                    }
                }
            }
        }
        .font(grid.textFont(.quiet))
        // The notice line is shorter than the footer, so its buttons are a size smaller.
        .controlSize(grid.noticeControlSize)
        .padding(.leading, grid.edge)
        .padding(.trailing, grid.trailing)
        .frame(height: grid.status)
    }

    private func action(_ command: PickerCommand) -> some View {
        let title = store.title(command)
        return actionButton(command, title: title)
            .focused(focus, equals: .notice(command))
            .help(PickerActionKey.help(title, glyph: store.key(for: command)?.glyph))
            .layoutPriority(1)
    }

    @ViewBuilder
    private func actionButton(_ command: PickerCommand, title: String) -> some View {
        let perform: () -> Void = { store.run(command) }
        if command == .dismissNotice, notice?.prompt != .openAtLogin {
            Button(action: perform) {
                Label(title, systemImage: "xmark").labelStyle(.iconOnly)
                    .frame(width: 22 * grid.s, height: 22 * grid.s)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .pickerKeyboardFocus(activate: perform)
            .accessibilityLabel(title)
        } else {
            Button(title, action: perform)
                .buttonStyle(.bordered)
                .pickerKeyboardFocus(activate: perform)
        }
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
