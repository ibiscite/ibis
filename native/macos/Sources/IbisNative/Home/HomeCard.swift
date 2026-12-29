import SwiftUI

/// Any card of the engine. One sheet and stable row ids stay while it answers.
struct HomeCardView: View {
    @ObservedObject var store: HomeStore
    let card: HomeCard
    var inline = false
    var section: HomeSection = .thisDocument
    @FocusState private var focused: String?
    /// The row that had the keyboard before the card was busy.
    @State private var left: String?
    /// What was typed since the last answer.
    @State private var typed: [String: String] = [:]
    @State private var pressed = false

    private func answer(_ act: CardAct) {
        left = focused
        if case .press = act { pressed = true } else { pressed = false }
        let key = pressed ? card.revision : card.base
        if inline {
            store.run(.card(act: act, revision: key, typed: typed.map { CardTyped(row: $0.key, text: $0.value) }), in: section)
        } else {
            store.answer(act, typed: typed, revision: key)
        }
    }

    private func button(_ role: CardRole) -> CardButton? { card.buttons.first { $0.role == role } }

    private func press(_ button: CardButton) {
        switch button.ask {
        case let .open(extensions):
            store.chooseFile(extensions: extensions) { answer(.press(button: button.role, file: $0)) }
        case let .save(file, _):
            store.chooseSaveDestination(name: file.basename, ext: file.extension) { answer(.press(button: button.role, file: $0.path)) }
        case nil: answer(.press(button: button.role, file: nil))
        }
    }

    private func help(_ button: CardButton) -> String {
        if case let .save(_, help) = button.ask { return help }
        return ""
    }

    private func draw(_ row: CardRow) -> some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
            VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
                if let choice = row.choice {
                    Picker(card.heading, selection: Binding(get: { choice.selected }, set: { option in
                        focused = row.id
                        answer(.choose(option: option, row: row.id))
                    })) {
                        ForEach(choice.options.indices, id: \.self) { index in
                            Text(choice.options[index]).tag(UInt64(index))
                        }
                    }
                    .labelsHidden()
                    .focused($focused, equals: row.id)
                }
                if let heading = row.heading {
                    Text(heading).font(.headline).accessibilityAddTraits(.isHeader)
                }
                if let action = row.action, case let .openLink(url) = action.target, let link = URL(string: url) {
                    Link(destination: link) { Text(action.label) }
                }
                if let tick = row.tick {
                    Toggle(isOn: Binding(get: { tick.on }, set: { on in
                        focused = row.id
                        answer(.set(on: on, row: row.id))
                    })) {
                        VStack(alignment: .leading) {
                            Text(row.title ?? "").fixedSize(horizontal: false, vertical: true)
                            if let line = row.line {
                                Text("− " + line.before).font(.callout.monospaced()).foregroundStyle(.secondary)
                                Text("+ " + line.after).font(.callout.monospaced())
                                ForEach(row.details ?? [], id: \.self) { Text($0).font(.caption).foregroundStyle(.secondary) }
                            }
                        }
                    }
                    .toggleStyle(.checkbox)
                    .modifier(TakesFocus(focused: $focused, id: row.input == nil ? row.id : nil))
                    .disabled(!tick.enabled)
                } else if let title = row.title {
                    Text(title).textSelection(.enabled)
                }
                if row.line == nil {
                    ForEach((row.details ?? []).indices, id: \.self) { index in
                        Text(row.details?[index] ?? "").foregroundStyle(.secondary).textSelection(.enabled)
                    }
                }
            }
            .accessibilityElement(children: row.tick == nil && row.action == nil && row.choice == nil ? .combine : .contain)
            if let input = row.input {
                TextField(input.label, text: Binding(
                    get: { typed[row.id] ?? input.value },
                    set: { text in
                        typed[row.id] = text
                        if store.preparingCard, let tick = row.tick {
                            answer(.set(on: tick.on, row: row.id))
                        }
                    }
                ))
                .focused($focused, equals: row.id)
            }
            if let more = row.more {
                DisclosureGroup(isExpanded: Binding(get: { more.lines != nil }, set: { open in
                    if open == (more.lines == nil) { answer(.open(open: open, row: row.id)) }
                })) {
                    ForEach((more.lines ?? []).indices, id: \.self) { index in
                        Text(more.lines?[index] ?? "").textSelection(.enabled)
                    }
                } label: {
                    Text(more.label).accessibilityLabel(Text(more.label + " " + (row.title ?? "")))
                }
                .foregroundStyle(.secondary)
            }
            if let action = row.action {
                switch action.target {
                case .openLink: EmptyView()
                default: Button(action.label) { store.perform(action) }.help(action.help)
                }
            }
        }
    }

    var body: some View {
        if inline {
            VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
                Text(card.heading).font(.headline).accessibilityAddTraits(.isHeader)
                if let message = card.message { Text(message).foregroundStyle(.secondary) }
                ForEach(card.rows, id: \.id) { draw($0) }
                ForEach(card.buttons, id: \.role) { button in
                    Button(button.label) { press(button) }
                        .buttonStyle(.borderedProminent)
                        .disabled(!button.enabled)
                        .accessibilityHint(help(button))
                        .help(help(button))
                }
            }
            .defaultFocus($focused, card.focus)
            .disabled(store.busy)
            .onChange(of: store.busy) { _, busy in
                if !busy { focused = left }
            }
        } else {
            sheet
        }
    }

    private var sheet: some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapGroup) {
            Text(card.heading).font(.headline).textSelection(.enabled)
            if store.preparingCard, let status = store.job?.status {
                Text(status)
            } else if let message = store.messages[.library] ?? card.message {
                Text(message).textSelection(.enabled)
            }
            ScrollViewReader { place in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
                        ForEach(card.rows, id: \.id) { draw($0) }
                    }
                    .padding(DesignTokens.gapRelated)
                }
                .defaultFocus($focused, card.focus)
                .onChange(of: card.revision) {
                    typed = typed.filter { id, text in
                        guard let input = card.rows.first(where: { $0.id == id })?.input else { return false }
                        return input.value != text
                    }
                    if pressed, let first = card.rows.first { place.scrollTo(first.id, anchor: .top) }
                    if let focus = card.focus {
                        left = focus
                        place.scrollTo(focus)
                    }
                    pressed = false
                }
                .onChange(of: store.busy) { _, busy in
                    if !busy { focused = left }
                }
            }
            .disabled(store.job != nil && !store.preparingCard)
            .frame(minHeight: 260, idealHeight: 440)
            HStack {
                ForEach(card.buttons.filter { $0.role == .back || $0.role == .more }, id: \.self) { button in
                    Button(button.label) { press(button) }.disabled(store.busy || !button.enabled)
                }
                if store.busy { ProgressView().controlSize(.small) }
                Spacer()
                if let cancel = button(.cancel) {
                    // The same button stops a long job, then closes the card.
                    Button(cancel.label) {
                        if store.busy { store.cancel() } else { store.showingSheet = false }
                    }
                    .keyboardShortcut(.cancelAction)
                    .disabled(store.busy && store.job?.cancellable != true)
                }
                if let main = button(.main) {
                    Button(main.label) { press(main) }
                        .keyboardShortcut(.defaultAction)
                        .disabled(store.busy || !main.enabled)
                }
            }
        }
        .padding(DesignTokens.gapSection)
        .frame(width: MacLayout.sheetSize.width)
        .interactiveDismissDisabled(store.busy)
    }
}

private struct TakesFocus: ViewModifier {
    let focused: FocusState<String?>.Binding
    let id: String?

    func body(content: Content) -> some View {
        if let id { content.focused(focused, equals: id) } else { content }
    }
}
