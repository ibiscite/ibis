import AppKit
import SwiftUI

struct PickerNoticeLine: View {
    let text: String
    let kind: PickerNoticeKind
    var notice: PickerNotice?
    @ObservedObject var store: PickerStore
    let grid: PickerGrid
    let width: CGFloat
    let focus: FocusState<PickerControl?>.Binding

    var body: some View {
        let screenFixes = store.screenRecordingFixes
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: grid.title - grid.edge - grid.icon) {
                Image(systemName: symbol)
                    .symbolRenderingMode(.multicolor)
                    .frame(width: grid.icon)
                    .accessibilityHidden(true)
                Text(text)
                    .lineLimit(screenFixes.isEmpty ? Self.maximumLines : nil)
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
            if !screenFixes.isEmpty {
                HStack(spacing: 8 * grid.s) {
                    ForEach(screenFixes, id: \.self) { fix in
                        let word: PickerWord = fix == .useCopiedScreenshot ? .useCopiedScreenshot : .allowScreenRecording
                        PickerTextAction(PickerWords.text(word), grid: grid) { store.runFix(fix) }
                            .pickerKeyboardFocus()
                            .focused(focus, equals: .screenRecordingFix(fix))
                    }
                }
                .padding(.leading, grid.title - grid.edge)
                .frame(height: grid.status)
            }
        }
        .pickerText(.quiet, grid)
        .padding(.leading, grid.edge)
        .padding(.trailing, grid.trailing)
        .frame(height: store.noticeHeight(grid, width: width))
    }

    static let maximumLines = 3

    /// A notice wraps rather than cut its own fix short. The band's height comes from laying
    /// the words out in the room the buttons leave at the panel's real width. Buttons are
    /// measured generously, so the words never get more room than they will have.
    static func height(text: String, actions: [String], dismiss: Bool, grid: PickerGrid, width: CGFloat,
                       lineLimit: Int? = maximumLines) -> CGFloat {
        let font = grid.fieldFont(.quiet)
        let actionFont = NSFont.systemFont(ofSize: max(12, 13 * grid.s), weight: .medium)
        let gap = grid.title - grid.edge - grid.icon
        let buttons = actions.reduce(0) { total, title in
            total + gap + ceil((title as NSString).size(withAttributes: [.font: actionFont]).width) + 20 * grid.s
        } + (dismiss ? gap + 22 * grid.s : 0)
        let room = max(1, width - grid.title - grid.trailing - buttons)
        let laidOut = (text as NSString).boundingRect(
            with: NSSize(width: room, height: .greatestFiniteMagnitude),
            options: [.usesLineFragmentOrigin, .usesFontLeading], attributes: [.font: font]
        )
        let line = ceil(font.ascender - font.descender + font.leading)
        let lines = max(1, Int((laidOut.height / line).rounded(.up)))
        return grid.status + CGFloat(min(lineLimit ?? lines, lines) - 1) * line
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
        case .offer, .onlineResult: "info.circle"
        case .tip: "lightbulb"
        case .remark: "info.circle"
        }
    }
}
