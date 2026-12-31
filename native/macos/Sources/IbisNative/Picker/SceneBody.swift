import SwiftUI

struct SceneBody: View {
    @ObservedObject var driver: SceneDriver
    var active = false
    @Environment(\.colorScheme) private var scheme
    @Environment(\.accessibilityReduceTransparency) private var solid
    @Environment(\.colorSchemeContrast) private var contrast
    @FocusState private var focusedNotice: String?
    @State private var hoveredNotice: UInt64?
    @FocusState private var focusedReference: String?
    @FocusState private var footer: String?
    @State private var showReferences = false
    @State private var focusOnExpansion: String?
    @State private var rows: [UInt64] = []
    private var scale: PickerScale { PickerScale(driver.textSize) }

    var body: some View {
        Group {
            if let scene = driver.scene {
                VStack(alignment: .leading, spacing: DesignTokens.gapGroup) {
                    if let hint = scene.hint { Text(verbatim: hint).pickerHeading(scale).lineLimit(3) }
                    ForEach(scene.says.prefix(1), id: \.id) { notice in
                        HStack(spacing: scale.tightSpacing) {
                            Text(verbatim: notice.text).font(scale.font(.subheadline)).foregroundStyle(supportingInk)
                                .fixedSize(horizontal: false, vertical: true)
                            ForEach(notice.buttons, id: \.self) { id in
                                button(id, in: scene).focused($focusedNotice, equals: id)
                            }
                            if let close = notice.close, let spec = scene.buttons.first(where: { $0.id == close }) {
                                RowButton(symbol: "xmark", label: .dismissSuggestion) {
                                    driver.click(close, in: scene)
                                }
                                .disabled(spec.off != nil)
                                .focused($focusedNotice, equals: close)
                                .foregroundStyle(supportingInk)
                            }
                        }
                        .padding(.leading, scale.titleInset)
                        .padding(.trailing, scale.rowPadding)
                        .onHover { inside in
                            hoveredNotice = inside ? notice.id : nil
                            pause(notice, in: scene, hovered: inside)
                        }
                        .onChange(of: focusedNotice) { _, _ in
                            pause(notice, in: scene, hovered: hoveredNotice == notice.id)
                        }
                    }
                    if let panel = scene.panel { panelView(panel, in: scene) }
                    else {
                        HStack(alignment: .top, spacing: scale.spacing) {
                            results(scene)
                            if let peek = scene.peek { peekView(peek, in: scene) }
                        }
                        if let line = scene.citation {
                            shelf(line, in: scene)
                                .padding(.horizontal, scale.rowPadding)
                                .padding(.vertical, scale.tightSpacing)
                                .background { shelfMaterial }
                                .anchor(.citation, if: ReviewState.requested != nil)
                        } else { Divider() }
                        let actions = HStack(spacing: DesignTokens.gapTight) {
                            if let id = scene.formatButton { button(id, in: scene, title: scene.format) }
                            else { Text(verbatim: scene.format) }
                            ForEach(scene.footer, id: \.self) { id in
                                if id != "add" || scene.buttons.contains(where: { $0.id == id && $0.off == nil }) {
                                    button(id, in: scene).focused($footer, equals: id)
                                }
                            }
                        }
                        ViewThatFits(in: .horizontal) {
                            HStack(spacing: DesignTokens.gapTight) {
                                actions
                                Spacer(minLength: 0)
                                delivery(scene)
                            }
                            VStack(alignment: .trailing, spacing: scale.tightSpacing) {
                                actions.frame(maxWidth: .infinity, alignment: .leading)
                                delivery(scene)
                            }
                        }
                        .buttonStyle(.bordered)
                        .buttonBorderShape(.capsule)
                        .controlSize(scale.footerControlSize)
                        .lineLimit(1)
                        .padding(.horizontal, scale.spacing)
                        .onChange(of: driver.focusFooter) {
                            footer = scene.main ?? scene.footer.last
                        }
                    }
                }
            } else { ProgressView().controlSize(.small) }
        }
        .onChange(of: driver.openingGeneration) {
            showReferences = false
            focusOnExpansion = nil
        }
        .dropDestination(for: String.self) { texts, _ in
            guard let scene = driver.scene, scene.panel == nil, texts.count == 1, let text = texts.first,
                  driver.window?.field.stringValue == "" else { return false }
            driver.press(.drop(what: .text(text: text)), on: scene)
            return true
        }
        .dropDestination(for: URL.self) { urls, _ in
            guard let scene = driver.scene, scene.panel == nil, urls.count == 1, let url = urls.first,
                  url.isFileURL, url.pathExtension.lowercased() == "pdf", driver.window?.field.stringValue == "" else { return false }
            driver.press(.drop(what: .file(path: url.path)), on: scene)
            return true
        }
        .font(scale.font(.body))
        .environment(\.appearsActive, active)
        .environment(\.pickerScale, scale)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }

    @ViewBuilder private func delivery(_ scene: PickerScene) -> some View {
        if let main = scene.main {
            button(main, in: scene)
                .buttonStyle(.borderedProminent)
                .tint(driver.catalog?.accent.pickerColor(contrast) ?? MacLayout.selection(true))
                .focused($footer, equals: main)
        }
    }

    private func pause(_ notice: PickerSay, in scene: PickerScene, hovered: Bool) {
        guard notice.close != nil || !notice.buttons.isEmpty else { return }
        let focused = focusedNotice.map { $0 == notice.close || notice.buttons.contains($0) } ?? false
        driver.press(.pauseNotice(paused: hovered || focused, say: notice.id), on: scene)
    }

    @ViewBuilder private func button(_ id: String, in scene: PickerScene, on: PickerSpot? = nil,
                                     title: String? = nil, marked: Bool? = nil) -> some View {
        if let spec = scene.buttons.first(where: { $0.id == id }) {
            Button {
                driver.click(id, in: scene, on: on)
            } label: {
                if let marked {
                    command(spec, marked: marked)
                } else {
                    let footer = id == scene.formatButton || scene.footer.contains(id) || id == scene.main
                    HStack(spacing: DesignTokens.gapTight) {
                        if spec.checked == true { Image(systemName: "checkmark") }
                        else if !footer, let symbol = spec.symbol { Image(systemName: symbol) }
                        Text(verbatim: title ?? spec.short ?? spec.label)
                        if id == scene.formatButton {
                            Image(systemName: "chevron.up.chevron.down").font(scale.labelFont)
                        } else if scene.filters.contains(where: { $0.button == id }) {
                            Image(systemName: "xmark").font(scale.labelFont)
                        } else if !footer || id == "cmd-Actions", let key = PickerActionKey(spec.keys.first) {
                            PickerKeycap(glyph: key.glyph)
                        }
                    }
                }
            }.disabled(spec.off != nil)
                .help(spec.off ?? spec.description ?? spec.label)
                .accessibilityLabel(spec.label)
                .accessibilityHint(spec.off ?? spec.description ?? spec.keys.first?.words ?? "")
        }
    }

    private func command(_ spec: PickerButton, marked: Bool) -> some View {
        let emphasized = marked && active
        return HStack(spacing: scale.iconGap) {
            ZStack {
                if spec.checked == true { Image(systemName: "checkmark") }
                else if let symbol = spec.symbol { Image(systemName: symbol) }
            }
            .frame(width: scale.iconWidth)
            .foregroundStyle(MacLayout.selectionInk(emphasized, otherwise: supportingInk))
            VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                Text(verbatim: spec.label)
                if let detail = spec.off ?? spec.description {
                    Text(verbatim: detail).font(scale.font(.subheadline))
                        .foregroundStyle(MacLayout.selectionInk(emphasized, otherwise: supportingInk))
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if let key = PickerActionKey(spec.keys.first) { PickerKeycap(glyph: key.glyph) }
        }
        .foregroundStyle(MacLayout.selectionInk(emphasized))
        .padding(.horizontal, scale.rowPadding)
        .padding(.vertical, scale.tightSpacing)
        .background(marked ? MacLayout.selection(active) : .clear, in: scale.cardShape)
        .contentShape(Rectangle())
    }

    private func buttons(_ ids: [String], in scene: PickerScene, on: PickerSpot? = nil) -> some View {
        ForEach(ids, id: \.self) { id in button(id, in: scene, on: on) }
    }

    private func searchMessage(_ title: String, detail: String?, actions: [String], in scene: PickerScene) -> some View {
        VStack(alignment: .leading, spacing: scale.spacing) {
            Text(verbatim: title).font(scale.font(.headline)).accessibilityAddTraits(.isHeader)
            if let detail, !detail.isEmpty {
                Text(verbatim: detail).font(scale.font(.subheadline)).foregroundStyle(supportingInk)
            }
            if !actions.isEmpty {
                ViewThatFits(in: .horizontal) {
                    HStack { buttons(actions, in: scene) }.fixedSize()
                    VStack(alignment: .leading) { buttons(actions, in: scene) }
                }
                .buttonStyle(.bordered)
                .buttonBorderShape(.capsule)
            }
        }
        .padding(.leading, scale.titleInset)
        .padding(.trailing, scale.rowPadding)
        .padding(.vertical, scale.spacing)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.fill.tertiary, in: scale.cardShape)
    }

    private func results(_ scene: PickerScene) -> some View {
        let offsets = scene.sections.dropLast().reduce([0]) { $0 + [($0.last ?? 0) + $1.rows.count] }
        return ScrollViewReader { proxy in
            ScrollView {
                // Not lazy: where scroll bars always show, a lazy list under the pointer adds and removes its bar without end.
                VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                    if scene.searching || driver.catalog?.libraries.first?.condition == .loading {
                        ProgressView().controlSize(.small)
                    }
                    if scene.library != nil || scene.count != nil {
                        HStack(spacing: DesignTokens.gapRelated) {
                            if let name = scene.library {
                                Text(verbatim: name).fontWeight(.semibold).lineLimit(1).truncationMode(.middle).help(name)
                            }
                            Spacer()
                            if let count = scene.count { Text(verbatim: count).fixedSize() }
                        }.pickerHeading(scale)
                    }
                    if !scene.searchTools.isEmpty { buttons(scene.searchTools, in: scene).padding(.leading, scale.titleInset) }
                    if !scene.filters.isEmpty {
                        ScrollView(.horizontal) {
                            HStack(spacing: DesignTokens.gapTight) {
                                ForEach(scene.filters, id: \.button) { chip in
                                    button(chip.button, in: scene, title: chip.label)
                                }
                            }
                            .buttonBorderShape(.capsule)
                            .controlSize(scale.chipControlSize)
                            .padding(.leading, scale.titleInset)
                            .padding(.trailing, scale.rowPadding)
                        }
                    }
                    if let clue = scene.clue {
                        searchMessage(clue.title, detail: clue.detail, actions: clue.buttons, in: scene)
                    }
                    if let empty = scene.empty {
                        searchMessage(empty.title, detail: empty.detail, actions: empty.buttons, in: scene)
                    }
                    ForEach(scene.sections.indices, id: \.self) { section in
                        let group = scene.sections[section]
                        if group.heading == true || group.word != nil {
                            HStack {
                                if let word = group.word {
                                    Button(word) {
                                        driver.type(word)
                                        driver.window?.focusSearch()
                                    }
                                } else {
                                    Text(verbatim: group.title ?? PickerWords.text(group.kind.word))
                                }
                                Spacer()
                                if let more = group.more { Text(verbatim: more) }
                            }.pickerHeading(scale)
                        }
                        ForEach(group.rows.indices, id: \.self) { offset in
                            let index = UInt64(offsets[section] + offset)
                            row(group.rows[offset], at: index, in: scene).id(index)
                        }
                    }
                }
            }.onPreferenceChange(VisibleRows.self) { indices in
                let ordered = indices.sorted()
                MainActor.assumeIsolated {
                    rows = ordered
                    driver.visibleRows = ordered
                }
            }.onChange(of: scene.marked) { _, mark in if let mark { proxy.scrollTo(mark) } }
        }
    }

    private func row(_ row: PickerRow, at index: UInt64, in scene: PickerScene) -> some View {
        let place = scene.rowMenus.first { $0.rows.contains(index) }
        let ref = scene.citation?.references.first { $0.item == row.id && $0.added }
        let marked = scene.marked == index
        let number = driver.numbering && driver.settled ? rows.firstIndex(of: index) : nil
        let shortcut = number.flatMap { offset -> String? in
            guard let command = scene.buttons.first(where: { $0.id == "cite-row" && $0.off == nil }),
                  command.keys.indices.contains(offset) else { return nil }
            return command.keys[offset].key
        }
        return ResultRow(row: row, highlighted: marked, emphasized: marked && active,
                         added: ref != nil, note: ref?.note, size: driver.catalog?.density ?? .medium,
                         showItemType: driver.catalog?.showItemType ?? true,
                         number: shortcut,
                         actions: place.map { RowActions(scene: scene, place: $0, driver: driver, index: index) }) { twice in
            let command = NSEvent.modifierFlags.contains(.command)
            if twice, !command, let id = place?.activate {
                driver.press(.button(id: id, on: .row(row: index)), on: scene)
            } else if !twice, command, let id = place?.toggle {
                driver.press(.button(id: id, on: .row(row: index)), on: scene)
            } else { driver.press(.row(row: index), on: scene) }
        }
        .background {
            GeometryReader { proxy in
                let bounds = proxy.bounds(of: .scrollView)
                let visible = bounds.map { $0.minY <= 0 && $0.maxY >= proxy.size.height } ?? false
                Color.clear.preference(key: VisibleRows.self, value: visible && place != nil ? [index] : [])
            }
        }
        .onDrag { driver.citationDrag(scene, row: index) }
        .contextMenu {
            if let place {
                ForEach(place.groups.indices, id: \.self) { at in
                    let group = place.groups[at]
                    Section {
                        buttons(group.buttons, in: scene, on: .row(row: index))
                    } header: {
                        if let label = group.label { Text(verbatim: label) }
                    }
                }
            }
        }
    }

    // A single glass surface spans the window. The shelf picks up its colour.
    @ViewBuilder private var shelfMaterial: some View {
        if solid || contrast == .increased {
            scale.cardShape.fill(Color(nsColor: .controlBackgroundColor))
                .overlay { scale.cardShape.strokeBorder(Color(nsColor: .separatorColor)) }
        } else {
            scale.cardShape.fill(.fill.tertiary)
                .overlay {
                    scale.cardShape.strokeBorder(
                        LinearGradient(colors: [.white.opacity(0.42), .white.opacity(0.06)], startPoint: .top, endPoint: .bottom))
                }
        }
    }

    private var quote: some View {
        Group {
            if let image = PickerArt.image("pickerQuote", in: scheme) {
                Image(nsImage: image).resizable().scaledToFit()
            } else {
                Image(systemName: "quote.opening")
            }
        }
        .frame(width: scale.iconWidth, height: scale.pointSize(.title3))
        .accessibilityHidden(true)
        .anchor(.citationQuote, if: ReviewState.requested != nil)
    }

    private func shelf(_ line: PickerCitationLine, in scene: PickerScene) -> some View {
        let preview = line.addPage != nil || line.display != nil || line.text != nil
        // Leave chosen works in reach while the search is empty.
        let disclose = preview && !scene.sections.isEmpty && !line.references.contains { $0.problem != nil }
        return VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
            if let replaces = line.replaces { Text(verbatim: replaces).foregroundStyle(supportingInk) }
            if preview {
                HStack(spacing: scale.iconGap) {
                    quote
                    Group {
                        if let page = line.addPage {
                            HStack(spacing: 0) {
                                Text(CitationText.styled(page.before, scale: scale, style: .title3))
                                button(page.button, in: scene, title: page.label).accessibilityLabel(page.description)
                                Text(CitationText.styled(page.after, scale: scale, style: .title3))
                            }
                        } else if let tree = line.display {
                            Text(CitationText.styled(tree, fallback: line.text ?? "", scale: scale, style: .title3))
                        } else if let text = line.text {
                            Text(verbatim: text).font(scale.font(.title3))
                        }
                    }
                    .lineLimit(2)
                    .help(line.text ?? "")
                    .frame(maxWidth: .infinity, minHeight: scale.bodyPoints * 2.8, alignment: .leading)
                    .contentShape(Rectangle())
                    .onTapGesture { if disclose && line.addPage == nil { showReferences.toggle() } }
                    .anchor(.citationText, if: ReviewState.requested != nil)
                    if disclose {
                        Button { showReferences.toggle() } label: {
                            HStack(spacing: scale.tightSpacing) {
                                if let count = line.count { Text(verbatim: count).font(scale.labelFont) }
                                Image(systemName: showReferences ? "chevron.up" : "chevron.down")
                                    .frame(width: DesignTokens.target, height: DesignTokens.target)
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(line.count ?? PickerWords.text(.chosenReferences))
                        .accessibilityAddTraits(showReferences ? .isSelected : [])
                        .anchor(.citationDisclosure, if: ReviewState.requested != nil)
                    }
                }
                .onDrag { driver.citationDrag(scene) }
            }
            if !disclose, let count = line.count {
                Text(verbatim: count).font(scale.labelFont).fontWeight(.semibold)
                    .padding(.leading, scale.iconWidth + scale.iconGap)
            }
            if line.writing { ProgressView().controlSize(.small) }
            if let loss = line.leftOut { Text(verbatim: loss).foregroundStyle(supportingInk) }
            if !disclose || showReferences {
                referenceList(line, in: scene, preview: preview)
                    .onAppear {
                        // The target must be mounted before SwiftUI can give it focus.
                        if let id = focusOnExpansion {
                            focusOnExpansion = nil
                            focusedReference = id
                        }
                    }
            }
        }
        .onChange(of: driver.moveToken) {
            guard let id = line.references.last(where: { $0.added })?.id else { return }
            if disclose && !showReferences {
                focusOnExpansion = id
                showReferences = true
            } else { focusedReference = id }
        }
        .onChange(of: focusedReference) { _, id in
            guard let id, let index = line.references.firstIndex(where: { $0.id == id }) else { return }
            driver.press(.button(id: "focus-reference", on: .reference(reference: UInt64(index))), on: scene)
        }
    }

    private func referenceList(_ line: PickerCitationLine, in scene: PickerScene, preview: Bool) -> some View {
        ScrollView {
            ForEach(line.references.indices, id: \.self) { index in
                let ref = line.references[index]
                let label = [ref.label, ref.note].compactMap { $0 }.joined(separator: " · ")
                HStack(spacing: scale.iconGap) {
                    if !preview && index == 0 { quote }
                    else {
                        Image(systemName: ref.added ? "checkmark.circle.fill" : "text.document")
                            .foregroundStyle(ref.added ? Color.accentColor : supportingInk)
                            .frame(width: scale.iconWidth)
                            .accessibilityHidden(true)
                    }
                    VStack(alignment: .leading, spacing: scale.tightSpacing) {
                        Text(verbatim: label).font(scale.font(preview ? .callout : .title3))
                            .lineLimit(2).help(label)
                            .accessibilityValue(ref.added ? PickerWords.text(.cited) : "")
                        if let problem = ref.problem { Text(verbatim: problem).foregroundStyle(.red) }
                    }
                    .focusable()
                    .focused($focusedReference, equals: ref.id)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(Rectangle())
                    .onTapGesture {
                        if ref.menu.first?.buttons.contains("details") == true {
                            driver.click("details", in: scene, on: .reference(reference: UInt64(index)))
                        } else { focusedReference = ref.id }
                    }
                    .onMoveCommand { direction in
                        if direction == .left || direction == .right {
                            let next = index + (direction == .left ? -1 : 1)
                            if line.references.indices.contains(next) { focusedReference = line.references[next].id }
                            else if direction == .right { driver.window?.focusSearch() }
                            return
                        }
                        guard ref.added, direction == .up || direction == .down else { return }
                        driver.press(.reorder(reference: UInt64(index), steps: direction == .up ? -1 : 1), on: scene)
                    }
                    Spacer(minLength: 0)
                    shelfActions(ref, index: index, in: scene)
                }
                .frame(minHeight: scale.bodyPoints * 2 + scale.spacing)
                .contextMenu {
                    ForEach(ref.menu.indices, id: \.self) { at in
                        let group = ref.menu[at]
                        Section {
                            buttons(group.buttons, in: scene, on: .reference(reference: UInt64(index)))
                        } header: {
                            if let label = group.label { Text(verbatim: label) }
                        }
                    }
                }
            }
        }.frame(maxHeight: min(130, CGFloat(line.references.count) * scale.bodyPoints * 3))
    }

    private func shelfActions(_ ref: PickerReference, index: Int, in scene: PickerScene) -> some View {
        let on = PickerSpot.reference(reference: UInt64(index))
        let choices = ref.menu.first?.buttons ?? []
        return HStack(spacing: scale.spacing) {
            ForEach(choices.filter { $0 != "repeat" }, id: \.self) { id in
                if (id == "details" || id.hasPrefix("remove:")), let spec = scene.buttons.first(where: { $0.id == id }) {
                    RowButton(symbol: id == "details" ? "chevron.down" : "xmark.circle", title: spec.label, key: spec.keys.first) {
                        driver.click(id, in: scene, on: on)
                    }
                    .foregroundStyle(supportingInk)
                    .disabled(spec.off != nil)
                } else {
                    button(id, in: scene, on: on)
                }
            }
        }
        .controlSize(scale.cardControlSize)
    }

    @ViewBuilder private func panelView(_ panel: PickerPanel, in scene: PickerScene) -> some View {
        switch panel {
        case let .menu(about, _, groups, marked, preview, _):
            if let about { Text(verbatim: about).pickerHeading(scale) }
            if let page = preview?.sample, let citation = preview?.citation {
                let sentenceOnly = page.heading == nil && page.noteMark == nil
                ScrollView {
                    PickerSamplePage(sample: page, citation: citation, entry: preview?.entry)
                }.frame(maxHeight: sentenceOnly ? 3 * scale.bodyPoints + scale.spacing : MacLayout.samplePageHeight)
            } else if let preview {
                if let citation = preview.citation { Text(verbatim: citation.text) }
                if let entry = preview.entry { Text(verbatim: entry.text) }
            }
            ScrollViewReader { proxy in
                ScrollView {
                    VStack(alignment: .leading, spacing: scale.tightSpacing) {
                        ForEach(groups.indices, id: \.self) { at in
                            if let label = groups[at].label {
                                Text(verbatim: label).pickerHeading(scale).padding(.vertical, scale.tightSpacing)
                            }
                            ForEach(groups[at].buttons, id: \.self) { id in
                                button(id, in: scene, marked: id == marked).buttonStyle(.plain).id(id)
                            }
                        }
                    }
                }
                .padding(.bottom, scale.tightSpacing)
                .onChange(of: marked) { _, id in if let id { proxy.scrollTo(id) } }
            }
        case let .details(close, examples, forms, locators, reference, order):
            if let refs = scene.citation?.references, reference < UInt64(refs.count) {
                let ref = refs[Int(reference)]
                ScrollView {
                    VStack(alignment: .leading, spacing: scale.spacing) {
                        HStack(spacing: scale.iconGap) {
                            quote
                            Text(verbatim: ref.label).font(scale.font(.headline))
                                .accessibilityAddTraits(.isHeader)
                        }
                        Divider()
                        DetailFields(driver: driver, scene: scene, ref: ref, index: reference,
                                     locators: locators, forms: forms, examples: examples, order: order)
                            .id(ref.id)
                    }
                    .padding(scale.rowPadding)
                    .background { shelfMaterial }
                }
                .scrollBounceBehavior(.basedOnSize)
            }
            HStack {
                Spacer()
                if close != "escape" { button("escape", in: scene) }
                button(close, in: scene).primaryActionStyle()
            }
            .buttonBorderShape(.capsule)
            .padding(.horizontal, scale.spacing)
        case let .ask(ids, changes, sends, text, title):
            Text(verbatim: title)
            ScrollView {
                VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
                    Text(verbatim: text.joined(separator: "\n"))
                    if let sends { Text(verbatim: sends) }
                    if let changes {
                        Text(verbatim: changes.summary)
                        Text(verbatim: changes.diff).monospaced()
                    }
                }.textSelection(.enabled)
            }.id(text)
            HStack {
                if let first = ids.first { button(first, in: scene).buttonStyle(.borderedProminent) }
                buttons(Array(ids.dropFirst()), in: scene)
                if !ids.contains("escape") { button("escape", in: scene) }
            }
        }
    }

    /// The marked paper beside the results. The search keeps the keyboard.
    private func peekView(_ peek: PickerPeekPanel, in scene: PickerScene) -> some View {
        let paper = peek.paper
        return VStack(alignment: .leading, spacing: scale.spacing) {
            ScrollView {
                VStack(alignment: .leading, spacing: DesignTokens.gapGroup) {
                    Text(verbatim: paper.heading).font(.headline)
                    if let match = paper.sentence {
                        Text(verbatim: match.place).foregroundStyle(supportingInk)
                        Text(match.styled(selected: false))
                    }
                    Text(verbatim: paper.publication.joined(separator: "\n"))
                    if let note = paper.note { Text(verbatim: note) }
                    if paper.pending { ProgressView() }
                    if let citation = paper.citation {
                        Text(verbatim: citation.label).font(.headline)
                        Text(CitationText.styled(citation.display, fallback: citation.text, scale: scale))
                    }
                    if let entry = paper.entry {
                        Text(verbatim: entry.label).font(.headline)
                        Text(CitationText.styled(entry.display, fallback: entry.text, scale: scale))
                    }
                    if let history = paper.history { Text(verbatim: history.joined(separator: "\n")) }
                }.textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
            }
            buttons(peek.buttons, in: scene)
            button(peek.close, in: scene)
        }
        .padding(.trailing, scale.rowPadding)
        .frame(maxWidth: .infinity, alignment: .leading)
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
    @FocusState private var editing: PickerDetailControl?
    // Keep typed text through delayed redraws, including a quick Tab away and back.
    @State private var edits: [PickerDetailControl: String] = [:]

    private func change(_ control: PickerDetailControl, text: String = "", term: LocatorTerm? = nil, form: CitationForm? = nil) {
        let d = ref.details
        let details = PickerDetails(form: form ?? d.form,
            locator: control == .locatorValue ? Locator(term: ref.locatorKind, value: text) : d.locator,
            prefix: control == .prefix ? text : d.prefix, suffix: control == .suffix ? text : d.suffix)
        driver.press(.details(control: control, details: details, locatorKind: term ?? ref.locatorKind, reference: index), on: scene)
    }

    var body: some View {
        Form {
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
                    let locator = locators.first { $0.term == ref.locatorKind }?.name ?? PickerWords.text(.page)
                    let label = control == .locatorValue ? locator : PickerWords.text(control == .prefix ? .before : .after)
                    TextField(label, text: Binding(get: { edits[control] ?? value ?? "" }, set: { text in
                        edits[control] = text
                        change(control, text: text)
                    }))
                        .focused($editing, equals: control)
                }
            }
        }
        .onAppear {
            if order.contains(.locatorValue) { editing = .locatorValue }
        }
    }
}

private extension PickerSectionKind {
    var word: PickerWord {
        switch self {
        case .chosen: .chosenReferences
        case .best: .best
        case .closest: .closest
        case .citedHere: .citedHere
        case .recentlyAdded: .recentlyAdded
        case .pasted: .pasted
        }
    }
}

private struct VisibleRows: PreferenceKey {
    static let defaultValue: [UInt64] = []
    static func reduce(value: inout [UInt64], nextValue: () -> [UInt64]) { value += nextValue() }
}

struct PickerHelp: View {
    let groups: [PickerShortcutGroup]
    let close: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapGroup) {
            ScrollView {
                VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
                    ForEach(groups.indices, id: \.self) { index in
                        let group = groups[index]
                        Text(verbatim: group.title).font(.headline)
                        ForEach(group.items.indices, id: \.self) { position in
                            let item = group.items[position]
                            HStack {
                                Text(verbatim: item.label)
                                Spacer()
                                ForEach(item.keys, id: \.self) { key in
                                    PickerKeycap(glyph: PickerActionKey(key)?.glyph ?? key.key)
                                }
                            }.accessibilityValue(item.keys.map(\.words).joined(separator: ", "))
                        }
                    }
                }
            }
            Button(PickerWords.text(.done)) { close() }.keyboardShortcut(.cancelAction)
        }.padding(DesignTokens.gapPage).frame(width: 480, height: 420)
    }
}

private extension View {
    func pickerHeading(_ scale: PickerScale) -> some View {
        font(scale.labelFont).foregroundStyle(supportingInk)
            .padding(.leading, scale.titleInset).padding(.trailing, scale.rowPadding)
    }
}
