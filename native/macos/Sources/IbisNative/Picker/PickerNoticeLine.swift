import AppKit
import SwiftUI

struct PickerNoticeLine: View {
    @Environment(\.pickerLayout) private var scale
    let notice: PickerNotice
    @ObservedObject var store: PickerStore
    let focus: FocusState<PickerControl?>.Binding

    var body: some View {
        HStack(spacing: scale.spacing) {
            PickerIconLine(symbol: symbol, name: "notice") {
                Text(notice.text)
                    .lineLimit(2)
                    .help(notice.text)
            }
            .foregroundStyle(.secondary)
            ForEach(store.shownNoticeCommands, id: \.self) { command in
                if command == .dismissNotice, notice.prompt == .openAtLogin {
                    action(command).accessibilityIdentifier("ibis.picker.login-offer.not-now")
                } else {
                    action(command)
                }
            }
        }
        .macTextStyle(.subheadline)
        .controlSize(scale.cardControlSize)
        .padding(.vertical, scale.tightSpacing)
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
        let help = [title, store.key(for: command)?.glyph].compactMap { $0 }.joined(separator: "  ")
        return actionButton(command, title: title, help: help)
            .focused(focus, equals: .notice(command))
            .anchor(.noticeAction(command))
            .help(help)
            .accessibilityHint(store.key(for: command)?.glyph ?? "")
            .pickerKeyHint(store.key(for: command), shown: store.numbers)
            .layoutPriority(1)
    }

    @ViewBuilder
    private func actionButton(_ command: PickerCommand, title: String, help: String) -> some View {
        let perform: () -> Void = { store.run(command) }
        if command == .dismissNotice, notice.prompt != .openAtLogin {
            RowButton(symbol: "xmark", label: .dismissNotice, ink: .secondary, animatesSymbol: false,
                      help: help, perform: perform)
                .pickerKeyboardFocus(activate: perform)
        } else {
            Button(title, action: perform)
                .buttonStyle(.bordered)
                .pickerKeyboardFocus(activate: perform)
        }
    }

    private var symbol: String {
        switch notice.kind {
        case .problem: "exclamationmark.triangle.fill"
        case .removal, .resumedDraft: "arrow.uturn.backward"
        case .copy: notice.status?.fix == .allowPaste ? "lock.circle" : "doc.on.clipboard"
        case .offer, .onlineResult: "info.circle"
        case .tip: "lightbulb"
        case .remark: "sparkle"
        }
    }
}
