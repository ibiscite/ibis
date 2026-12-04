import AppKit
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
                .lineLimit(2)
                .fixedSize(horizontal: false, vertical: true)
                .help(text)
                .frame(maxWidth: .infinity, alignment: .leading)
            if notice != nil {
                ForEach(store.shownNoticeCommands, id: \.self) { command in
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
        .frame(height: store.noticeHeight(grid))
    }

    /// A notice wraps onto a second line rather than cut its own fix short. The band's height
    /// comes from measuring the words against the room its buttons leave.
    static func height(text: String, actions: [String], dismiss: Bool, grid: PickerGrid) -> CGFloat {
        let font = grid.fieldFont(.quiet)
        let actionFont = NSFont.systemFont(ofSize: font.pointSize * 13 / 12, weight: .medium)
        let gap = grid.title - grid.edge - grid.icon
        let buttons = actions.reduce(0) { width, title in
            width + gap + ceil((title as NSString).size(withAttributes: [.font: actionFont]).width) + 16 * grid.s
        } + (dismiss ? gap + 22 * grid.s : 0)
        let room = grid.width - grid.title - grid.trailing - buttons
        let wraps = (text as NSString).size(withAttributes: [.font: font]).width > room
        return grid.status + (wraps ? ceil(font.ascender - font.descender + font.leading) : 0)
    }

    private func action(_ command: PickerCommand) -> some View {
        let title = store.title(command)
        return actionButton(command, title: title)
            .focused(focus, equals: .notice(command))
            // The key lives in the help tag and the Actions menu, not drawn beside the button.
            .help([title, store.key(for: command)?.glyph].compactMap { $0 }.joined(separator: "  "))
            .accessibilityHint(store.key(for: command)?.glyph ?? "")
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
            PickerTextAction(title, grid: grid, perform: perform)
                .pickerKeyboardFocus()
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
