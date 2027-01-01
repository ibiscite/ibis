import SwiftUI

private extension PickerCitationLine {
    var showsPreview: Bool { addPage != nil || display != nil || text != nil }

    // Never hide a reference that needs attention behind the disclosure.
    var canDisclose: Bool {
        (showsPreview || count != nil && references.allSatisfy(\.added))
            && !references.isEmpty && !references.contains { $0.problem != nil }
    }
}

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
    @State private var pendingReferenceFocus: String?
    @State private var rows: [UInt64] = []
    private var scale: PickerScale { driver.scale }

    var body: some View {
        Group {
            if let scene = driver.scene {
                let shelfOnly = scene.panel == nil && scene.peek == nil && scene.clue == nil && scene.empty == nil
                    && scene.searchTools.isEmpty && scene.filters.isEmpty && !scene.searching
                    && scene.sections.allSatisfy { $0.rows.isEmpty } && scene.citation?.canDisclose == true
                    && driver.citation.allSatisfy(\.added) && !driver.referencesExpanded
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
                        if !shelfOnly && (!driver.referencesExpanded || scene.citation?.canDisclose != true) {
                            HStack(alignment: .top, spacing: scale.spacing) {
                                results(scene)
                                if let peek = scene.peek {
                                    Divider()
                                    peekView(peek, in: scene).id(peek.item)
                                }
                            }
                        }
                        if let line = scene.citation { shelf(line, in: scene) }
                        else { Divider() }
                        let actions = HStack(spacing: DesignTokens.gapTight) {
                            if let id = scene.formatButton {
                                button(id, in: scene, title: scene.format).focused($footer, equals: id)
                            } else { Text(verbatim: scene.format) }
                            ForEach(scene.footer, id: \.self) { id in
                                button(id, in: scene)
                                    .buttonStyle(.plain)
                                    .padding(.horizontal, scale.spacing)
                                    .frame(minHeight: DesignTokens.target)
                                    .contentShape(Rectangle())
                                    .focused($footer, equals: id)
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
                            footer = scene.citation?.canDisclose == true
                                ? "citationDisclosure" : scene.footer.last ?? scene.formatButton
                        }
                    }
                }
                .fixedSize(horizontal: false, vertical: shelfOnly)
                .onGeometryChange(for: CGFloat?.self) { shelfOnly ? $0.size.height : nil } action: { height in
                    driver.window?.fitShelf(height)
                }
            } else { ProgressView().controlSize(.small) }
        }
        .onPreferenceChange(AnchorFrames.self) { anchors in
            if ReviewState.requested != nil { driver.reviewAnchors = anchors }
        }
        .onChange(of: driver.openingGeneration) {
            pendingReferenceFocus = nil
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
                .anchor(.delivery, if: ReviewState.requested != nil && scene.buttons.contains { $0.id == main && $0.off != nil })
        }
    }

    private func pause(_ notice: PickerSay, in scene: PickerScene, hovered: Bool) {
        guard notice.close != nil || !notice.buttons.isEmpty else { return }
        let focused = focusedNotice.map { $0 == notice.close || notice.buttons.contains($0) } ?? false
        driver.press(.pauseNotice(paused: hovered || focused, say: notice.id), on: scene)
    }

    // Details removes the shelf from the view tree. Return to the same paper
    // when it comes back, even if the citation style changed its position.
    private func activate(_ id: String, in scene: PickerScene, on spot: PickerSpot?) {
        if id == "details", case let .reference(index) = spot,
           let refs = scene.citation?.references, index < UInt64(refs.count) {
            pendingReferenceFocus = refs[Int(index)].id
        }
        driver.click(id, in: scene, on: spot)
    }

    @ViewBuilder private func button(_ id: String, in scene: PickerScene, on: PickerSpot? = nil,
                                     title: String? = nil, marked: Bool? = nil) -> some View {
        if let spec = scene.buttons.first(where: { $0.id == id }) {
            Button {
                activate(id, in: scene, on: on)
            } label: {
                if let marked {
                    command(spec, marked: marked)
                } else {
                    let footer = id == scene.formatButton || scene.footer.contains(id) || id == scene.main
                    HStack(spacing: DesignTokens.gapTight) {
                        if spec.checked == true { Image(systemName: "checkmark") }
                        else if id == "references" { Image(systemName: "chevron.backward") }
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
                .onKeyPress(.return) {
                    guard case .menu = scene.panel, scene.footer.contains(id), spec.off == nil else { return .ignored }
                    activate(id, in: scene, on: on)
                    return .handled
                }
                .help(spec.off ?? spec.description ?? spec.label)
                .accessibilityLabel(spec.label)
                .accessibilityHint(spec.off ?? spec.description ?? spec.keys.first?.words ?? "")
        }
    }

    private func command(_ spec: PickerButton, marked: Bool) -> some View {
        let emphasized = marked && active
        return HStack(spacing: scale.iconGap) {
            ZStack {
                if spec.off != nil { Image(systemName: "minus.circle") }
                else if spec.checked == true { Image(systemName: "checkmark") }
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
            if spec.off == nil, let key = PickerActionKey(spec.keys.first) { PickerKeycap(glyph: key.glyph) }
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

    @ViewBuilder private func cardActions(_ actions: [String], in scene: PickerScene) -> some View {
        if !actions.isEmpty {
            ViewThatFits(in: .horizontal) {
                HStack { buttons(actions, in: scene) }.fixedSize()
                VStack(alignment: .leading) { buttons(actions, in: scene) }
            }
            .buttonStyle(.bordered)
            .buttonBorderShape(.capsule)
        }
    }

    private func searchMessage(_ title: String, detail: String?, actions: [String], in scene: PickerScene) -> some View {
        VStack(alignment: .leading, spacing: scale.spacing) {
            Text(verbatim: title).font(scale.font(.headline)).accessibilityAddTraits(.isHeader)
            if let detail, !detail.isEmpty {
                Text(verbatim: detail).font(scale.font(.subheadline)).foregroundStyle(.primary)
            }
            cardActions(actions, in: scene)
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
            // The floating panel already supplies the glass. The citation is a
            // reading surface, shared with the inline editor and its controls.
            scale.cardShape.fill(.regularMaterial)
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

    @ViewBuilder private func citationText(_ line: PickerCitationLine, in scene: PickerScene?) -> some View {
        if let scene, let page = line.addPage {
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

    // A long citation can scroll in the expanded shelf without pushing delivery
    // off the window. Short previews keep their natural height.
    @ViewBuilder private func previewText(_ line: PickerCitationLine, in scene: PickerScene) -> some View {
        let text = citationText(line, in: scene)
        if driver.referencesExpanded {
            ViewThatFits(in: .vertical) {
                text.fixedSize(horizontal: false, vertical: true)
                ScrollView { text.frame(maxWidth: .infinity, alignment: .leading) }
            }
            .frame(maxHeight: scale.bodyPoints * 5, alignment: .leading)
            .fixedSize(horizontal: false, vertical: true)
        } else {
            text.lineLimit(2).truncationMode(.middle)
        }
    }

    private func shelf(_ line: PickerCitationLine, in scene: PickerScene) -> some View {
        let preview = line.showsPreview
        let disclose = line.canDisclose
        return VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
            if let replaces = line.replaces { Text(verbatim: replaces).foregroundStyle(supportingInk) }
            if preview || disclose {
                HStack(spacing: scale.iconGap) {
                    quote
                    previewText(line, in: scene)
                        .help(line.text ?? "")
                        .frame(maxWidth: .infinity, minHeight: scale.bodyPoints * 2.8, alignment: .leading)
                        .contentShape(Rectangle())
                        .onTapGesture { if disclose && line.addPage == nil { driver.referencesExpanded.toggle() } }
                        .anchor(.citationText, if: ReviewState.requested != nil)
                    if disclose {
                        Button { driver.referencesExpanded.toggle() } label: {
                            HStack(spacing: scale.tightSpacing) {
                                if let count = line.count { Text(verbatim: count).font(scale.labelFont) }
                                Image(systemName: driver.referencesExpanded ? "chevron.up" : "chevron.down")
                                    .font(scale.labelFont.weight(.semibold))
                            }
                            .frame(minHeight: DesignTokens.target)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.bordered)
                        .buttonBorderShape(.capsule)
                        .controlSize(scale.cardControlSize)
                        .focused($footer, equals: "citationDisclosure")
                        .onKeyPress(.return) {
                            driver.referencesExpanded.toggle()
                            return .handled
                        }
                        .accessibilityLabel(line.count ?? PickerWords.text(.chosenReferences))
                        .accessibilityValue(line.text ?? "")
                        .accessibilityAddTraits(driver.referencesExpanded ? .isSelected : [])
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
            if !disclose || driver.referencesExpanded {
                ScrollView { references(line, in: scene, preview: preview) }
                    .frame(maxHeight: disclose ? .infinity : min(130, CGFloat(line.references.count) * scale.bodyPoints * 3))
            }
        }
        .padding(.horizontal, scale.rowPadding)
        .padding(.vertical, scale.tightSpacing)
        .background { shelfMaterial }
        .anchor(.citation, if: ReviewState.requested != nil)
        .onChange(of: driver.moveToken) {
            guard let id = line.references.last(where: { $0.added })?.id else { return }
            if disclose && !driver.referencesExpanded {
                pendingReferenceFocus = id
                driver.referencesExpanded = true
            } else { focusedReference = id }
        }
        .onChange(of: focusedReference) { _, id in
            guard let id, let index = line.references.firstIndex(where: { $0.id == id }) else { return }
            driver.press(.button(id: "focus-reference", on: .reference(reference: UInt64(index))), on: scene)
        }
    }

    private func references(_ line: PickerCitationLine, in scene: PickerScene, preview: Bool) -> some View {
        VStack(alignment: .leading, spacing: scale.tightSpacing) {
            ForEach(line.references.indices, id: \.self) { index in
                let ref = line.references[index]
                let spot = PickerSpot.reference(reference: UInt64(index))
                let label = [ref.label, ref.note].compactMap { $0 }.joined(separator: " · ")
                let title = VStack(alignment: .leading, spacing: scale.tightSpacing) {
                    Text(verbatim: label).font(scale.font(preview ? .callout : .title3))
                        .lineLimit(2).help(label)
                    if let problem = ref.problem { Text(verbatim: problem).foregroundStyle(.red) }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
                HStack(spacing: scale.iconGap) {
                    Image(systemName: ref.added ? "checkmark.circle.fill" : "text.document")
                        .foregroundStyle(ref.added ? Color.accentColor : supportingInk)
                        .frame(width: scale.iconWidth)
                        .accessibilityHidden(true)
                    if ref.menu.first?.buttons.contains("details") == true,
                       scene.buttons.contains(where: { $0.id == "details" && $0.off == nil }) {
                        Button { activate("details", in: scene, on: spot) } label: { title }
                            .buttonStyle(.plain)
                            .accessibilityValue(ref.added ? PickerWords.text(.cited) : "")
                            .help(PickerWords.text(.details))
                            .focusable()
                            .focused($focusedReference, equals: ref.id)
                            .onMoveCommand { direction in
                                guard scene.panel == nil else { return }
                                if direction == .left || direction == .right {
                                    let next = index + (direction == .left ? -1 : 1)
                                    if line.references.indices.contains(next) { focusedReference = line.references[next].id }
                                    else if direction == .right { driver.window?.focusSearch() }
                                } else if ref.added, direction == .up || direction == .down {
                                    driver.press(.reorder(reference: UInt64(index), steps: direction == .up ? -1 : 1), on: scene)
                                }
                            }
                    } else { title }
                    if scene.panel == nil {
                        Menu { referenceCommands(ref, in: scene, on: spot) } label: {
                            Image(systemName: "ellipsis").frame(width: DesignTokens.target, height: DesignTokens.target)
                        }
                        .menuStyle(.borderlessButton)
                        .menuIndicator(.hidden)
                        .fixedSize()
                        .accessibilityLabel(PickerWords.text(.commands))
                        .help(PickerWords.text(.commands))
                    }
                }
                .frame(minHeight: scale.bodyPoints * 2 + scale.spacing)
                .id(ref.id)
                .contextMenu {
                    if scene.panel == nil { referenceCommands(ref, in: scene, on: spot) }
                }
                if case let .details(close, examples, forms, locators, reference, order) = scene.panel,
                   reference == UInt64(index) {
                    DetailFields(driver: driver, scene: scene, ref: ref, index: reference,
                                 locators: locators, forms: forms, examples: examples, order: order)
                        .id("details-\(ref.id)")
                        .formStyle(.columns)
                        .padding(.leading, scale.iconWidth + scale.iconGap)
                        .padding(.trailing, DesignTokens.gapTight)
                        .onSubmit { driver.press(.button(id: close, on: nil), on: scene) }
                }
            }
        }
        .task {
            guard scene.panel == nil, let id = pendingReferenceFocus else { return }
            // Let the inline field resign before asking its replacement row for focus.
            await Task.yield()
            guard !Task.isCancelled, driver.scene?.panel == nil else { return }
            pendingReferenceFocus = nil
            if line.references.contains(where: { $0.id == id }) { focusedReference = id }
        }
    }

    private func referenceCommands(_ ref: PickerReference, in scene: PickerScene, on spot: PickerSpot) -> some View {
        ForEach(ref.menu.indices, id: \.self) { at in
            let group = ref.menu[at]
            Section { buttons(group.buttons.filter { $0 != "details" }, in: scene, on: spot) }
        }
    }

    @ViewBuilder private func panelView(_ panel: PickerPanel, in scene: PickerScene) -> some View {
        switch panel {
        case let .menu(about, _, groups, marked, preview, _):
            if !scene.footer.isEmpty {
                HStack(spacing: scale.spacing) {
                    buttons(scene.footer, in: scene)
                        .controlSize(scale.cardControlSize)
                        .buttonBorderShape(.capsule)
                        .layoutPriority(1)
                    if let about {
                        Text(verbatim: about).font(scale.labelFont).foregroundStyle(supportingInk)
                    }
                }
                .padding(.horizontal, scale.rowPadding)
            } else if let about { Text(verbatim: about).pickerHeading(scale) }
            let choices = ScrollViewReader { proxy in
                ScrollView {
                    VStack(alignment: .leading, spacing: scale.tightSpacing) {
                        ForEach(groups.indices, id: \.self) { at in
                            if let label = groups[at].label {
                                Text(verbatim: label).pickerHeading(scale).padding(.vertical, scale.tightSpacing)
                            }
                            ForEach(groups[at].buttons, id: \.self) { id in
                                if let spec = scene.buttons.first(where: { $0.id == id }), spec.off != nil {
                                    // A refusal is explanatory text, not a dimmed action.
                                    command(spec, marked: false).accessibilityElement(children: .combine).id(id)
                                } else {
                                    button(id, in: scene, marked: id == marked).buttonStyle(.plain).id(id)
                                }
                            }
                        }
                    }
                }
                .padding(.bottom, scale.tightSpacing)
                .onChange(of: marked) { _, id in if let id { proxy.scrollTo(id) } }
            }
            if let preview {
                HStack(alignment: .top, spacing: scale.spacing) {
                    choices.frame(maxWidth: .infinity)
                    ScrollView {
                        if let page = preview.sample, let citation = preview.citation {
                            PickerSamplePage(sample: page, citation: citation, entry: preview.entry)
                        } else {
                            if let citation = preview.citation { Text(verbatim: citation.text) }
                            if let entry = preview.entry { Text(verbatim: entry.text) }
                        }
                    }
                    .frame(maxWidth: .infinity)
                }
            } else { choices }
        case let .details(close, _, _, _, reference, _):
            if let line = scene.citation, reference < UInt64(line.references.count) {
                VStack(alignment: .leading, spacing: scale.tightSpacing) {
                    if line.showsPreview {
                        HStack(spacing: scale.iconGap) {
                            quote
                            citationText(line, in: nil)
                                .lineLimit(2).truncationMode(.middle).help(line.text ?? "")
                        }
                    }
                    ScrollViewReader { proxy in
                        ScrollView { references(line, in: scene, preview: line.showsPreview) }
                            .onChange(of: line.references[Int(reference)].id, initial: true) { _, id in
                                proxy.scrollTo(id, anchor: .top)
                            }
                    }
                }
                .padding(.horizontal, scale.rowPadding)
                .padding(.vertical, scale.tightSpacing)
                .background { shelfMaterial }
            }
            HStack {
                Spacer()
                if close != "escape" { button("escape", in: scene) }
                button(close, in: scene).primaryActionStyle()
            }
            .buttonBorderShape(.capsule)
            .padding(.horizontal, scale.spacing)
        case let .ask(ids, changes, sends, text, title):
            if let changes {
                AdditionReview(title: title, changes: changes, text: text, sends: sends)
                    .id(changes.confirm)
                    .padding(scale.rowPadding)
                    .background { shelfMaterial }
                let actions = Group {
                    buttons(Array(ids.dropFirst()), in: scene)
                    if !ids.contains("escape") { button("escape", in: scene) }
                    if let first = ids.first { button(first, in: scene).primaryActionStyle() }
                }
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: scale.spacing) { actions }.fixedSize()
                    VStack(alignment: .trailing, spacing: scale.tightSpacing) { actions }
                }
                .frame(maxWidth: .infinity, alignment: .trailing)
                .controlSize(scale.cardControlSize)
                .buttonBorderShape(.capsule)
                .padding(.horizontal, scale.spacing)
            } else {
                Text(verbatim: title)
                ScrollView {
                    VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
                        Text(verbatim: text.joined(separator: "\n"))
                        if let sends { Text(verbatim: sends) }
                    }.textSelection(.enabled)
                }.id(text)
                HStack {
                    if let first = ids.first { button(first, in: scene).buttonStyle(.borderedProminent) }
                    buttons(Array(ids.dropFirst()), in: scene)
                    if !ids.contains("escape") { button("escape", in: scene) }
                }
            }
        }
    }

    /// The marked paper beside the results. The search keeps the keyboard.
    private func peekView(_ peek: PickerPeekPanel, in scene: PickerScene) -> some View {
        let paper = peek.paper
        // A standalone Peek already has Close as the picker's main action.
        let actions = peek.buttons + (scene.main == peek.close ? [] : [peek.close])
        return VStack(alignment: .leading, spacing: scale.spacing) {
            ScrollView {
                VStack(alignment: .leading, spacing: scale.spacing) {
                    VStack(alignment: .leading, spacing: scale.tightSpacing) {
                        Text(verbatim: paper.heading).font(scale.font(.headline)).accessibilityAddTraits(.isHeader)
                        if !paper.publication.isEmpty {
                            Text(verbatim: paper.publication.joined(separator: "\n"))
                                .font(scale.font(.callout)).foregroundStyle(supportingInk)
                        }
                    }.textSelection(.enabled)
                    if let match = paper.sentence {
                        VStack(alignment: .leading, spacing: scale.tightSpacing) {
                            Text(verbatim: match.place).font(scale.labelFont).foregroundStyle(supportingInk)
                            Text(match.styled(selected: false))
                        }.textSelection(.enabled)
                    }
                    Divider()
                    if let note = paper.note {
                        Text(verbatim: note).font(scale.labelFont).foregroundStyle(supportingInk).textSelection(.enabled)
                    }
                    if paper.pending { ProgressView().controlSize(scale.chipControlSize) }
                    if let citation = paper.citation { PeekSample(sample: citation) }
                    if let entry = paper.entry { PeekSample(sample: entry) }
                    if let history = paper.history, !history.isEmpty {
                        DisclosureGroup(PickerWords.text(.settingsRecentCitations)) {
                            Text(verbatim: history.joined(separator: "\n")).font(scale.font(.callout))
                                .frame(maxWidth: .infinity, alignment: .leading).textSelection(.enabled)
                        }
                        .font(scale.labelFont.weight(.semibold))
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.trailing, scale.rowPadding)
            }
            .scrollBounceBehavior(.basedOnSize)
            cardActions(actions, in: scene).controlSize(scale.cardControlSize)
        }
        .frame(maxWidth: .infinity, alignment: .topLeading)
    }
}

private struct PeekSample: View {
    let sample: PickerPeekText
    @Environment(\.pickerLayout) private var scale

    var body: some View {
        VStack(alignment: .leading, spacing: scale.tightSpacing) {
            Text(verbatim: sample.label).font(scale.labelFont.weight(.semibold)).accessibilityAddTraits(.isHeader)
            Text(CitationText.styled(sample.display, fallback: sample.text, scale: scale, style: .callout, singleLine: false))
                .frame(maxWidth: .infinity, alignment: .leading)
                .textSelection(.enabled)
        }
    }
}

private struct AdditionReview: View {
    let title: String
    let changes: ChangeSet
    let text: [String]
    let sends: String?
    @Environment(\.pickerLayout) private var scale
    @State private var showsDiff = false

    var body: some View {
        VStack(alignment: .leading, spacing: scale.spacing) {
            HStack(alignment: .firstTextBaseline) {
                Text(verbatim: title).font(scale.font(.title3).weight(.semibold))
                    .accessibilityAddTraits(.isHeader)
                Spacer(minLength: scale.spacing)
                Text(verbatim: changes.summary).font(scale.font(.callout)).foregroundStyle(supportingInk)
            }
            if !changes.file.isEmpty {
                Text(verbatim: changes.file).font(scale.font(.callout)).foregroundStyle(supportingInk)
                    .lineLimit(1).truncationMode(.middle).help(changes.file).textSelection(.enabled)
            }
            Divider()
            if showsDiff || changes.presentation == .diff {
                UnifiedDiffView(diff: changes.diff)
            } else {
                ScrollView {
                    VStack(alignment: .leading, spacing: scale.spacing) {
                        ForEach(changes.entries.indices, id: \.self) { index in
                            EntryChangeRow(entry: changes.entries[index])
                        }
                        if let contents = text.first {
                            let preview = Text(verbatim: contents.trimmingCharacters(in: .newlines))
                                .fixedSize(horizontal: false, vertical: true)
                                .textSelection(.enabled)
                            if changes.entries.isEmpty {
                                preview
                            } else {
                                DisclosureGroup(SettingsDeclaration.text("home-local-details")) {
                                    preview.font(scale.font(.callout).monospaced())
                                        .frame(maxWidth: .infinity, alignment: .leading)
                                }
                            }
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .scrollBounceBehavior(.basedOnSize)
            }
            if text.count > 1 {
                Text(verbatim: text.dropFirst().joined(separator: "\n"))
                    .font(scale.font(.callout)).textSelection(.enabled)
            }
            if let sends { Text(verbatim: sends).textSelection(.enabled) }
            if changes.presentation == .diff, let contents = text.first {
                DisclosureGroup(SettingsDeclaration.text("home-local-details")) {
                    ScrollView { Text(verbatim: contents).font(scale.font(.callout).monospaced()).textSelection(.enabled) }
                }
            } else if !changes.diff.isEmpty {
                Toggle(SettingsDeclaration.text("home-show-diff"), isOn: $showsDiff).toggleStyle(.checkbox)
            }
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
