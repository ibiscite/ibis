import SwiftUI

@MainActor
final class PreviewLinkState: ObservableObject, Identifiable {
    typealias Command = PreviewWireLinkCommand

    @Published private(set) var dialog: PreviewWireLinkDialog
    @Published private(set) var query: String
    @Published private(set) var error: String?
    private let request: (PreviewWireLinkRequest) async throws -> PreviewWireReply
    private let finish: (PreviewWireReply?) -> Void
    private var pending: [(Command, UInt64?)] = []
    @Published private var running = false
    private var closed = false
    private var revision = 0
    private var turn: UInt64

    init(_ dialog: PreviewWireLinkDialog,
         request: @escaping (PreviewWireLinkRequest) async throws -> PreviewWireReply,
         finish: @escaping (PreviewWireReply?) -> Void) {
        self.dialog = dialog
        query = dialog.query
        turn = dialog.turn
        self.request = request
        self.finish = finish
    }

    func cancel() {
        guard !closed else { return }
        closed = true
        pending = [(.cancel, nil)]
        finish(nil)
        start()
    }

    var canConfirm: Bool {
        !running && dialog.turn == turn && dialog.query == query && dialog.confirmEnabled
    }

    func send(_ command: Command, visibleTurn: UInt64? = nil) {
        guard !closed else { return }
        // A Return during search cannot become consent to the next result.
        if command == .confirm {
            guard canConfirm, visibleTurn == dialog.turn else { return }
        }
        if case .search(let text) = command {
            guard text != query else { return }
            revision += 1
            query = text
            pending.removeAll()
        }
        pending.append((command, visibleTurn))
        start()
    }

    private func start() {
        guard !running else { return }
        running = true
        Task {
            defer { running = false }
            while !pending.isEmpty {
                let (command, visibleTurn) = pending.removeFirst()
                let sent = revision
                do {
                    let reply = try await request(.init(command: command, doc: dialog.doc, turn: visibleTurn ?? turn))
                    switch reply {
                    case .link(let value):
                        guard value.doc == dialog.doc else { throw CocoaError(.fileReadCorruptFile) }
                        // Even an obsolete search consumed its turn.
                        turn = value.turn
                        if !closed, sent == revision, value.query == query {
                            dialog = value
                            error = nil
                        }
                    case .linked(_, let doc, _, _, _, _, _):
                        guard doc == dialog.doc else { throw CocoaError(.fileReadCorruptFile) }
                        closed = true
                        finish(reply)
                        return
                    case .empty where command == .cancel: return
                    case .started, .cancelled, .failure, .empty, .effect, .open, .page, .tile,
                         .outline, .hits, .goTo, .text, .selection, .keys, .words:
                        throw CocoaError(.fileReadCorruptFile)
                    }
                } catch {
                    if closed { continue }
                    if sent != revision { continue }
                    pending.removeAll()
                    if let failure = error as? PreviewFailure {
                        self.error = SettingsDeclaration.text(failure.error)
                    } else {
                        self.error = pickerError(error)
                    }
                }
            }
        }
    }
}

struct PreviewLinkSheet: View {
    @ObservedObject var state: PreviewLinkState

    var body: some View {
        let dialog = state.dialog
        VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
            Text(dialog.title).font(.headline)
            searchField(dialog)
            if let notice = dialog.notice { Text(notice) }
            if let error = state.error { Text(error).foregroundStyle(.red).textSelection(.enabled) }
            ScrollViewReader { proxy in
                List(selection: Binding(get: { dialog.chosen }, set: { row in
                    if let row, row != dialog.chosen { state.send(.choose(row: row)) }
                })) {
                    if dialog.query == state.query {
                        ForEach(dialog.rows.indices, id: \.self) { index in
                            let row = dialog.rows[index]
                            VStack(alignment: .leading) {
                                Text(row.title).font(.headline)
                                Text(row.byline).foregroundStyle(.secondary)
                                Text(row.source)
                                if let reason = row.reason { Text(reason).italic() }
                            }
                            .accessibilityElement(children: .combine)
                            .tag(UInt64(index))
                        }
                    }
                }
                .accessibilityLabel(dialog.query == state.query ? dialog.countLabel : dialog.searchLabel)
                .onChange(of: dialog.query) {
                    AccessibilityNotification.Announcement(dialog.countLabel).post()
                }
                .overlay {
                    if dialog.query == state.query, let empty = dialog.empty { Text(empty) }
                }
                .onChange(of: dialog.turn) {
                    if let row = dialog.chosen { proxy.scrollTo(Int(row)) }
                }
            }
            Toggle(dialog.createLabel, isOn: Binding(get: { dialog.createSelected }, set: { _ in state.send(.create) }))
                .toggleStyle(.button)
                .disabled(!dialog.createEnabled)
            HStack {
                Spacer()
                Button(dialog.cancelLabel) { state.cancel() }
                Button(dialog.confirmLabel) { state.send(.confirm, visibleTurn: dialog.turn) }
                    .buttonStyle(.borderedProminent)
                    .disabled(!state.canConfirm)
            }
        }
        .padding()
        .frame(minWidth: 420, idealWidth: 540, minHeight: 360, idealHeight: 480)
        .onExitCommand { state.cancel() }
        .onDisappear { state.cancel() }
    }

    func searchField(_ dialog: PreviewWireLinkDialog) -> NativeTextField {
        NativeTextField(text: state.query, focusOnAttach: true, placeholder: dialog.searchLabel,
                        label: dialog.searchLabel, style: .search,
                        command: { command($0, turn: dialog.turn) }) {
            state.send(.search(query: $0))
        }
    }

    private func command(_ selector: Selector, turn: UInt64) -> Bool {
        switch selector {
        case #selector(NSResponder.moveUp(_:)): state.send(.previous)
        case #selector(NSResponder.moveDown(_:)): state.send(.next)
        case #selector(NSResponder.insertNewline(_:)): state.send(.confirm, visibleTurn: turn)
        case #selector(NSResponder.cancelOperation(_:)): state.cancel()
        default: return false
        }
        return true
    }
}
