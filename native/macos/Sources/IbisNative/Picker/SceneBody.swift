import SwiftUI

struct SceneBody: View {
    @ObservedObject var driver: SceneDriver
    @FocusState private var focusedNotice: UInt64?
    @State private var hoveredNotice: UInt64?
    @FocusState private var focusedReference: String?
    private var scale: PickerScale { PickerScale(driver.textSize) }

    var body: some View {
        Group {
            if let scene = driver.scene {
                VStack(alignment: .leading, spacing: DesignTokens.gapGroup) {
                    if let hint = scene.hint { Text(verbatim: hint).foregroundStyle(.secondary).lineLimit(3) }
                    ForEach(scene.says, id: \.id) { notice in
                        HStack {
                            Text(verbatim: notice.text)
                            buttons(notice.buttons, in: scene)
                            if let close = notice.close { button(close, in: scene) }
                        }
                        .focused($focusedNotice, equals: notice.id)
                        .onHover { inside in
                            guard notice.close != nil else { return }
                            hoveredNotice = inside ? notice.id : nil
                            driver.press(.pauseNotice(paused: inside || focusedNotice == notice.id, say: notice.id), on: scene)
                        }
                        .onChange(of: focusedNotice) { _, id in
                            if notice.close != nil {
                                driver.press(.pauseNotice(paused: id == notice.id || hoveredNotice == notice.id, say: notice.id), on: scene)
                            }
                        }
                    }
                    if let panel = scene.panel { panelView(panel, in: scene) }
                    else {
                        results(scene)
                        if let line = scene.citation { shelf(line, in: scene) }
                        Divider()
                        HStack {
                            if let id = scene.formatButton { button(id, in: scene, title: scene.format) }
                            else { Text(verbatim: scene.format) }
                            buttons(scene.footer, in: scene)
                            Spacer()
                            if let main = scene.main { button(main, in: scene).buttonStyle(.borderedProminent) }
                        }
                    }
                }
            } else { ProgressView().controlSize(.small) }
        }
        .dropDestination(for: URL.self) { urls, _ in
            guard let scene = driver.scene, scene.panel == nil, urls.count == 1, let url = urls.first,
                  url.isFileURL, url.pathExtension.lowercased() == "pdf", driver.window?.field.stringValue == "" else { return false }
            driver.press(.drop(what: .file(path: url.path)), on: scene)
            return true
        }
        .environment(\.pickerScale, scale)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }

    @ViewBuilder private func button(_ id: String, in scene: PickerScene, on: PickerSpot? = nil, title: String? = nil) -> some View {
        if let spec = scene.buttons.first(where: { $0.id == id }) {
            Button {
                driver.press(.button(id: id, on: on), on: scene)
            } label: {
                HStack {
                    if spec.checked == true { Image(systemName: "checkmark") }
                    Text(verbatim: title ?? spec.short ?? spec.label)
                }
            }.disabled(spec.off != nil).help(spec.off ?? spec.description ?? spec.label)
        }
    }

    private func buttons(_ ids: [String], in scene: PickerScene, on: PickerSpot? = nil) -> some View {
        ForEach(ids, id: \.self) { id in button(id, in: scene, on: on) }
    }

    private func results(_ scene: PickerScene) -> some View {
        let rows = scene.sections.flatMap(\.rows)
        return ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                    if !scene.searchTools.isEmpty { buttons(scene.searchTools, in: scene) }
                    if !scene.filters.isEmpty {
                        ScrollView(.horizontal) {
                            HStack(spacing: DesignTokens.gapTight) {
                                ForEach(scene.filters, id: \.button) { chip in
                                    button(chip.button, in: scene, title: chip.label)
                                }
                            }
                        }
                    }
                    if let clue = scene.clue {
                        Text(verbatim: clue.title).font(.headline)
                        Text(verbatim: clue.detail).foregroundStyle(.secondary)
                        buttons(clue.buttons, in: scene)
                    }
                    if let empty = scene.empty {
                        Text(verbatim: empty.title).font(.headline)
                        if let detail = empty.detail { Text(verbatim: detail).foregroundStyle(.secondary) }
                        buttons(empty.buttons, in: scene)
                    }
                    ForEach(rows.indices, id: \.self) { index in
                        row(rows[index], at: UInt64(index), in: scene).id(UInt64(index))
                    }
                }
            }.onChange(of: scene.marked) { _, mark in if let mark { proxy.scrollTo(mark) } }
        }
    }

    private func row(_ row: PickerRow, at index: UInt64, in scene: PickerScene) -> some View {
        let place = scene.rowMenus.first { $0.rows.contains(index) }
        return HStack {
            ResultRow(row: row, highlighted: scene.marked == index, emphasized: false,
                      added: scene.citation?.references.contains(where: { $0.item == row.id && $0.added }) == true,
                      note: nil, number: nil, size: driver.catalog?.density ?? .medium,
                      showItemType: driver.catalog?.showItemType ?? true)
                .onTapGesture(count: 2) {
                    if let id = place?.activate { driver.press(.button(id: id, on: .row(row: index)), on: scene) }
                }.onTapGesture { driver.press(.row(row: index), on: scene) }
            if let toggle = place?.toggle { button(toggle, in: scene, on: .row(row: index)) }
        }.padding(DesignTokens.gapRelated).background(
            scene.marked == index ? Color.accentColor.opacity(0.16) : .clear,
            in: RoundedRectangle(cornerRadius: DesignTokens.radiusControl)
        )
            .onDrag { driver.citationDrag(scene, row: index) }
            .contextMenu { buttons(place?.groups.flatMap(\.buttons) ?? [], in: scene, on: .row(row: index)) }
    }

    private func shelf(_ line: PickerCitationLine, in scene: PickerScene) -> some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
            if let count = line.count { Text(verbatim: count).foregroundStyle(.secondary) }
            if let replaces = line.replaces { Text(verbatim: replaces).foregroundStyle(.secondary) }
            if let tree = line.display {
                Text(CitationText.styled(tree, fallback: line.text ?? "", scale: scale)).onDrag { driver.citationDrag(scene) }
            } else if let text = line.text { Text(verbatim: text).textSelection(.enabled).onDrag { driver.citationDrag(scene) } }
            if let page = line.addPage { button(page.button, in: scene) }
            if let loss = line.leftOut { Text(verbatim: loss).foregroundStyle(.secondary) }
            ScrollView {
                ForEach(line.references.indices, id: \.self) { index in
                    let ref = line.references[index]
                    HStack {
                        VStack(alignment: .leading) {
                            Text(verbatim: [ref.label, ref.note].compactMap { $0 }.joined(separator: " · ")).lineLimit(1)
                            if let problem = ref.problem { Text(verbatim: problem).foregroundStyle(.red) }
                        }
                        .focusable()
                        .focused($focusedReference, equals: ref.id)
                        .onTapGesture { focusedReference = ref.id }
                        .onChange(of: focusedReference) { _, id in
                            if id == ref.id {
                                driver.press(.button(id: "focus-reference", on: .reference(reference: UInt64(index))), on: scene)
                            }
                        }
                        Spacer()
                        let choices = ref.menu.flatMap(\.buttons)
                        buttons(choices.filter { $0 != "repeat" }, in: scene, on: .reference(reference: UInt64(index)))
                    }.contextMenu {
                        buttons(ref.menu.flatMap(\.buttons), in: scene, on: .reference(reference: UInt64(index)))
                    }
                }
            }.frame(maxHeight: min(130, CGFloat(line.references.count) * 50))
        }
    }

    @ViewBuilder private func panelView(_ panel: PickerPanel, in scene: PickerScene) -> some View {
        switch panel {
        case let .menu(about, _, groups, marked, preview, _):
            if let about { Text(verbatim: about).foregroundStyle(.secondary) }
            if let page = preview?.sample, let citation = preview?.citation {
                ScrollView {
                    PickerSamplePage(sample: page, citation: citation, entry: preview?.entry)
                }.frame(maxHeight: 176)
            }
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(alignment: .leading) {
                        ForEach(groups.indices, id: \.self) { at in
                            if let label = groups[at].label { Text(verbatim: label).foregroundStyle(.secondary) }
                            ForEach(groups[at].buttons, id: \.self) { id in
                                button(id, in: scene).buttonStyle(.plain).padding(DesignTokens.gapTight)
                                    .background(id == marked ? Color.accentColor.opacity(0.2) : .clear).id(id)
                            }
                        }
                    }
                }.onChange(of: marked) { _, id in if let id { proxy.scrollTo(id) } }
            }
        case let .details(close, examples, forms, locators, reference, order):
            if let refs = scene.citation?.references, reference < UInt64(refs.count) {
                DetailFields(driver: driver, scene: scene, ref: refs[Int(reference)], index: reference,
                             locators: locators, forms: forms, examples: examples, order: order)
            }
            button(close, in: scene)
        case let .ask(ids, _, sends, text, title):
            Text(verbatim: title)
            ScrollView { Text(verbatim: text.joined(separator: "\n")).textSelection(.enabled) }
            if let sends { Text(verbatim: sends) }
            buttons(ids, in: scene)
        case let .paper(ids, close, _, paper):
            ScrollView {
                VStack(alignment: .leading, spacing: DesignTokens.gapGroup) {
                    Text(verbatim: paper.heading).font(.headline)
                    Text(verbatim: paper.publication.joined(separator: "\n"))
                    if let note = paper.note { Text(verbatim: note) }
                    if paper.pending { ProgressView() }
                    if let citation = paper.citation {
                        Text(verbatim: citation.label).font(.headline)
                        Text(verbatim: citation.text)
                    }
                    if let entry = paper.entry {
                        Text(verbatim: entry.label).font(.headline)
                        Text(verbatim: entry.text)
                    }
                    if let history = paper.history { Text(verbatim: history.joined(separator: "\n")) }
                }.textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
            }
            buttons(ids, in: scene)
            button(close, in: scene)
        }
    }
}

private struct DetailFields: View {
    let driver: SceneDriver
    let scene: PickerScene
    let ref: PickerReference
    let index: UInt64
    let locators: [PickerLocator]
    let forms: [CitationForm]
    let examples: FormDetails?
    let order: [PickerDetailControl]

    private func change(_ control: PickerDetailControl, text: String = "", term: LocatorTerm? = nil, form: CitationForm? = nil) {
        let d = ref.details
        let details = PickerDetails(form: form ?? d.form,
            locator: control == .locatorValue ? Locator(term: ref.locatorKind, value: text) : d.locator,
            prefix: control == .prefix ? text : d.prefix, suffix: control == .suffix ? text : d.suffix)
        driver.press(.details(control: control, details: details, locatorKind: term ?? ref.locatorKind, reference: index), on: scene)
    }

    var body: some View {
        Form {
            Text(verbatim: ref.label).font(.headline)
            ForEach(order, id: \.self) { control in
                switch control {
                case .locatorKind:
                    Picker(PickerWords.text(.locatorType), selection: Binding(get: { ref.locatorKind }, set: { change(control, term: $0) })) {
                        ForEach(locators, id: \.term) { item in Text(verbatim: item.name).tag(item.term) }
                    }
                case .showAs:
                    Picker(PickerWords.text(.showAs), selection: Binding(get: { ref.details.form ?? forms.first }, set: { change(control, form: $0) })) {
                        ForEach(forms, id: \.self) { item in
                            let option = examples?.forms.first { $0.form == item }
                            let label = driver.catalog?.forms.first { $0.form == item }?.name ?? item.rawValue
                            Text(verbatim: label + (option?.example.map { "   " + $0 } ?? ""))
                                .tag(Optional(item)).disabled(option?.reason != nil)
                        }
                    }
                default:
                    let value = control == .prefix ? ref.details.prefix : control == .suffix ? ref.details.suffix : ref.details.locator?.value
                    TextField(PickerWords.text(control == .prefix ? .before : control == .suffix ? .after : .page), text: Binding(get: { value ?? "" }, set: { change(control, text: $0) }))
                }
            }
        }
    }
}
