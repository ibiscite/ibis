import AppKit
import SwiftUI

struct PickerNoticeLine: View {
    private static let linkDetector = try? NSDataDetector(types: NSTextCheckingResult.CheckingType.link.rawValue)
    @Environment(\.pickerLayout) private var scale
    let notice: PickerNotice
    @ObservedObject var store: PickerStore
    let focus: FocusState<PickerControl?>.Binding
    @State private var hovering = false

    var body: some View {
        HStack(spacing: scale.spacing) {
            PickerIconLine(symbol: symbol, name: "notice") {
                VStack(alignment: .leading, spacing: scale.tightSpacing) {
                    Text(message)
                        // Room for the whole text a lookup asks to send.
                        .lineLimit(8)
                        .help(notice.text)
                    ForEach(notice.copies?.links ?? [], id: \.self) { link in
                        if let url = URL(string: link.url) {
                            Link(destination: url) { Text(verbatim: link.label) }
                                .multilineTextAlignment(.leading)
                                .help(link.url)
                        }
                    }
                }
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
        .onHover { hovering = $0 }
        .onChange(of: interactingNotice, initial: true) { old, new in
            if let new, old != new { store.interactWithNotice(new, paused: true) }
            if let old, old != new { store.interactWithNotice(old, paused: false) }
        }
        .onDisappear {
            if let id = interactingNotice { store.interactWithNotice(id, paused: false) }
        }
    }

    private var interactingNotice: UInt64? {
        if hovering { return notice.id }
        if case .notice? = focus.wrappedValue { return notice.id }
        return nil
    }

    private var message: AttributedString {
        var message = AttributedString(notice.text)
        guard notice.copies == nil, notice.kind == .onlineResult, let detector = Self.linkDetector else { return message }
        let range = NSRange(notice.text.startIndex..., in: notice.text)
        for match in detector.matches(in: notice.text, range: range) {
            guard let url = match.url, ["https", "http"].contains(url.scheme?.lowercased()),
                  let textRange = Range(match.range, in: notice.text),
                  let linkRange = Range(textRange, in: message) else { continue }
            message[linkRange].link = url
        }
        return message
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
        case .problem: notice.status?.cause == .libraryWarnings ? "checklist" : "exclamationmark.triangle.fill"
        case .undo, .resumedDraft: "arrow.uturn.backward"
        case .copy: notice.status?.fix == .allowPaste ? "lock.circle" : "doc.on.clipboard"
        case .offer, .onlineResult: "info.circle"
        case .tip: "lightbulb"
        case .remark: "sparkle"
        }
    }
}

/// A failure only this app knows of, such as a missing permission. It takes the notice's place.
struct PickerProblemLine: View {
    @Environment(\.pickerLayout) private var scale
    let problem: String
    @ObservedObject var store: PickerStore
    let focus: FocusState<PickerControl?>.Binding

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: scale.spacing) {
            PickerIconLine(symbol: "exclamationmark.circle", name: "problem") {
                VStack(alignment: .leading, spacing: scale.tightSpacing) {
                    Text(problem)
                    HStack {
                        ForEach(store.screenRecordingFixes, id: \.self) { fix in
                            let perform = { store.runFix(fix) }
                            Button(PickerWords.text(fix == .useCopiedScreenshot ? .useCopiedScreenshot : .allowScreenRecording),
                                   action: perform)
                                .buttonStyle(.bordered)
                                .pickerKeyboardFocus(activate: perform)
                                .focused(focus, equals: .clientFix(fix))
                        }
                    }
                    .controlSize(scale.cardControlSize)
                }
                if let recovery = store.clientRecovery {
                    Button(PickerWords.text(recovery.word), action: recovery.perform).buttonStyle(.bordered)
                }
            }
            RowButton(symbol: "xmark", label: .dismissNotice, ink: .secondary, animatesSymbol: false,
                      perform: store.dismissClientProblem)
        }
        .macTextStyle(.subheadline)
        .padding(.vertical, scale.tightSpacing)
        .anchor(.status)
    }
}
