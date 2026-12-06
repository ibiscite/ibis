import AppKit
import SwiftUI

struct PickerNoticeLine: View {
    let notice: PickerNotice
    @ObservedObject var store: PickerStore
    let grid: PickerGrid
    let focus: FocusState<PickerControl?>.Binding
    var besidePreview = false

    var body: some View {
        HStack(spacing: 6 * grid.s) {
            Image(systemName: symbol)
                .accessibilityHidden(true)
            Text(notice.text)
                .lineLimit(notice.placement == .banner ? 2 : 1)
                .help(notice.text)
                .frame(maxWidth: .infinity, alignment: .leading)
            ForEach(store.shownNoticeCommands, id: \.self) { command in
                if command == .dismissNotice, notice.prompt == .openAtLogin {
                    action(command).accessibilityIdentifier("ibis.picker.login-offer.not-now")
                } else {
                    action(command)
                }
            }
        }
        .pickerText(.quiet, grid)
        .padding(.horizontal, besidePreview ? 0 : grid.edge)
        .frame(height: notice.placement == .banner ? grid.banner : grid.status)
        .background(notice.placement == .banner ? Color.primary.opacity(0.06) : .clear)
        .anchor(.status)
        .onChange(of: notice.opening, initial: true) { _, _ in store.noticeShown(notice) }
        .onChange(of: notice.prompt) { _, _ in store.noticeShown(notice) }
        .task(id: notice.text) {
            if notice.kind == .remark || notice.kind == .resumedDraft {
                try? await Task.sleep(for: .seconds(8))
                if !Task.isCancelled { store.updateNoticeContext() }
            }
        }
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
        if command == .dismissNotice, notice.prompt != .openAtLogin {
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
        switch notice.kind {
        case .problem: "exclamationmark.triangle.fill"
        case .removal, .resumedDraft: "arrow.uturn.backward"
        case .copy: "doc.on.clipboard"
        case .offer, .onlineResult: "info.circle"
        case .tip: "lightbulb"
        case .remark: "info.circle"
        }
    }
}
