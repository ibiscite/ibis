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
    @State private var shareHeight: CGFloat?
    private var sample: CardRow? { card.rows.first { $0.preview != nil } }
    // While a new format is being prepared, the engine temporarily removes the sample.
    private var sharing: Bool { shareHeight != nil || sample != nil }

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
            store.chooseSaveDestination(name: file.basename, ext: file.extension) { url, _ in
                answer(.press(button: button.role, file: url.path))
            }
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
                    CardPicker(title: row.title ?? card.heading, choice: choice, sharing: sharing, selection: Binding(get: { choice.selected }, set: { option in
                        focused = row.id
                        answer(.choose(option: option, row: row.id))
                    }))
                    .focused($focused, equals: row.id)
                }
                if let heading = row.heading {
                    Text(heading).font(.headline).accessibilityAddTraits(.isHeader)
                }
                if let action = row.action, case let .openLink(url) = action.target, let link = URL(string: url) {
                    Link(destination: link) { Text(action.label) }
                }
                HStack(alignment: .firstTextBaseline, spacing: DesignTokens.gapRelated) {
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
                    } else if row.choice == nil, let title = row.title {
                        Text(title).textSelection(.enabled)
                    }
                    if let more = row.more {
                        Spacer(minLength: 0)
                        let open = more.lines != nil
                        Toggle(isOn: Binding(get: { open }, set: { answer(.open(open: $0, row: row.id)) })) {
                            Label(more.label, systemImage: open ? "chevron.down" : "chevron.forward")
                        }
                        .toggleStyle(.button)
                        .buttonStyle(.borderless)
                        .controlSize(.small)
                        .fixedSize()
                        .accessibilityLabel(Text(more.label + " " + (row.title ?? "")))
                    }
                }
                if let preview = row.preview {
                    let lines = SharePreview.lines(row.details ?? [], styled: preview.styled ?? [])
                    if !lines.isEmpty {
                        GroupBox {
                            VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
                                ForEach(lines.indices, id: \.self) { index in
                                    let entry = (preview.first ..< preview.first + preview.entries).contains(UInt64(index))
                                    let line = Text(lines[index]).monospaced(entry && preview.monospaced)
                                        .foregroundStyle(entry ? Color.primary : supportingInk)
                                        .fixedSize(horizontal: false, vertical: true)
                                    if preview.selectable { line.textSelection(.enabled) } else { line }
                                }
                            }
                            .padding(DesignTokens.gapRelated)
                            .frame(maxWidth: .infinity, alignment: .leading)
                        }
                    }
                    CardFileActions(store: store, preview: preview, revision: card.revision)
                } else if row.line == nil {
                    ForEach((row.details ?? []).indices, id: \.self) { index in
                        Text(row.details?[index] ?? "").foregroundStyle(.secondary).textSelection(.enabled)
                    }
                }
            }
            .accessibilityElement(children: row.tick == nil && row.action == nil && row.choice == nil && row.preview == nil ? .combine : .contain)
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
            if let lines = row.more?.lines {
                VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                    ForEach(lines.indices, id: \.self) { Text(lines[$0]).textSelection(.enabled) }
                }
                .foregroundStyle(supportingInk)
                .padding(.leading, DesignTokens.gapPage)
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
                        .primaryActionStyle()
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
            Text(card.heading).font(.title3.weight(.semibold))
                .accessibilityAddTraits(.isHeader).textSelection(.enabled)
            if store.preparingCard, let status = store.job?.status {
                Text(status)
            } else if let message = store.messages[.library] ?? card.message {
                Text(message).foregroundStyle(supportingInk).textSelection(.enabled)
            }
            if let report = store.cardReport {
                Text(report.message).textSelection(.enabled)
                if let link = report.link, let url = URL(string: link), url.scheme == "https", store.model != nil {
                    Link(SettingsDeclaration.text("send-open"), destination: url)
                }
            }
            ScrollViewReader { place in
                ScrollView {
                    SteadyStack(count: card.rows.count, spacing: sharing ? DesignTokens.gapGroup : DesignTokens.gapRelated) {
                        ForEach(card.rows, id: \.id) { draw($0) }
                    }
                    .padding(DesignTokens.gapRelated)
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { height in
                        if sample != nil { shareHeight = min(ceil(height), MacLayout.sheetSize.height) }
                    }
                }
                .defaultFocus($focused, card.focus)
                .onChange(of: card.revision, initial: true) {
                    if let preview = sample {
                        NoticeHUD.announce(([card.message].compactMap { $0 } + (preview.details ?? [])).joined(separator: "\n"))
                    }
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
                    if !busy { focused = card.focus ?? left }
                }
            }
            .disabled(store.busy && !store.preparingCard)
            .frame(minHeight: sharing ? nil : 260, idealHeight: shareHeight ?? MacLayout.sheetSize.height, maxHeight: shareHeight)
            Divider()
            HStack {
                ForEach(card.buttons.filter { $0.role == .back || $0.role == .more }, id: \.self) { button in
                    Button(button.label) { press(button) }.disabled(store.busy || !button.enabled)
                }
                if let extra = button(.extra) {
                    Button(extra.label, systemImage: "square.and.arrow.up") { press(extra) }
                        .disabled(!extra.enabled || store.busy)
                }
                if store.busy { ProgressView().controlSize(.small) }
                Spacer()
                if let cancel = button(.cancel) {
                    // The same button stops a long job, then closes the card.
                    Button(cancel.label) {
                        if store.busy { store.cancel() } else { store.showingSheet = false }
                    }
                    .keyboardShortcut(.cancelAction)
                    .disabled(!cancel.enabled || (store.busy && store.job?.cancellable != true))
                }
                if let main = button(.main) {
                    let primary = Button(main.label) { press(main) }.disabled(store.busy || !main.enabled)
                    if main.explicit == true {
                        primary.primaryActionStyle()
                    } else { primary.keyboardShortcut(.defaultAction) }
                }
            }
        }
        .padding(DesignTokens.gapSection)
        .frame(width: sharing ? MacLayout.homeMinimumSize.width - 2 * DesignTokens.gapSection : MacLayout.sheetSize.width)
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

/// Keep the original indices when filtering, including when two labels are identical.
private struct CardPicker: View {
    let title: String
    let choice: CardChoice
    let sharing: Bool
    @Binding var selection: UInt64
    @State private var searching = false

    var body: some View {
        if sharing {
            HStack {
                Text(title).frame(width: MacLayout.settingsProgressWidth, alignment: .trailing)
                controls.labelsHidden()
            }
        } else {
            controls
        }
    }

    private var controls: some View {
        HStack {
            Picker(title, selection: $selection) {
                ForEach(choice.options.indices, id: \.self) { index in
                    Text(choice.options[index]).tag(UInt64(index))
                }
            }
            .frame(width: sharing ? MacLayout.settingsFieldWidth : nil, alignment: .leading)
            if !sharing || choice.options.count > 12 { searchButton }
        }
    }

    private var searchButton: some View {
        Button { searching = true } label: {
            Label(title, systemImage: "magnifyingglass").labelStyle(.iconOnly)
        }
        .accessibilityLabel("\(PickerWords.text(.search)) \(title)")
        .popover(isPresented: $searching) {
            CitationStyleSearch(prompt: title, defaultLabel: nil, selection: Binding(get: { nil }, set: {
                if let id = $0?.id, let index = UInt64(id) { selection = index }
            }), search: { query in
                choice.options.enumerated().compactMap { index, label in
                    query.isEmpty || label.localizedStandardContains(query)
                        ? SettingsCatalogueOption(id: String(index), label: label) : nil
                }
            }, choosing: $searching)
        }
    }
}
