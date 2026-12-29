import AppKit
import SwiftUI

/// Library destinations, then open and recent documents.
struct HomeSidebar: View {
    @ObservedObject var store: HomeStore

    enum Item: Hashable {
        case document(URL)
        case section(HomeSection)
        case list(HomeLibraryListId)
    }

    // Per-document lists can run to hundreds. Keep those in Filter and Sort.
    private var sidebarLists: [HomeLibraryList] {
        (store.library?.lists ?? []).filter { list in
            switch list.id {
            case .citedIn, .collection, .kind: false
            case .citedSinceOpening: list.count > 0 || store.libraryFilters.list == list.id
            case .addedByAi, .cited: true
            }
        }
    }

    private var selection: Binding<Item?> {
        Binding {
            if store.section == .thisDocument {
                return store.document.map { .document(URL(fileURLWithPath: $0.path)) }
            }
            if let id = store.libraryFilters.list, sidebarLists.contains(where: { $0.id == id }) { return .list(id) }
            return .section(store.section)
        } set: { item in
            switch item {
            case let .document(url):
                if store.document?.path == url.path { store.select(.thisDocument) } else { store.open(url) }
            case .section(.library): store.visitLibrary(nil)
            case let .list(id): store.visitLibrary(id)
            case let .section(section): store.select(section)
            case nil: break
            }
        }
    }

    var body: some View {
        List(selection: selection) {
            if let words = store.model?.words {
                if let library = store.model?.sections.first(where: { $0.section == .library }) {
                    row(library.title, symbol: icon(.library), selected: selection.wrappedValue == .section(.library),
                        anchor: HomeSection.library.rawValue)
                        .tag(Item.section(.library))
                    ForEach(sidebarLists, id: \.id) { list in
                        Label(list.title, systemImage: list.symbol)
                            .lineLimit(1)
                            .help(list.title)
                            .badge(Int(clamping: list.count))
                            .tag(Item.list(list.id))
                    }
                    if let check = store.overview?.actions.first(where: { $0.target == .checkLibrary }) {
                        HomeActionButton(store: store, action: check, symbol: "checklist")
                            .buttonStyle(.plain)
                            .selectionDisabled()
                            .disabled(store.section != .library || store.libraryLoading || store.libraryReadError != nil)
                    }
                }
                Section {
                    ForEach(store.sidebarDocuments, id: \.self) { url in
                        row(url.lastPathComponent, symbol: "doc.text", selected: store.section == .thisDocument
                            && store.document?.path == url.path, anchor: HomeSection.thisDocument.rawValue)
                            .help(url.lastPathComponent)
                            .tag(Item.document(url))
                    }
                    Button(action: store.chooseDocument) {
                        Label(words.chooseDocument, systemImage: "plus")
                    }
                    .buttonStyle(.plain)
                    .selectionDisabled()
                } header: {
                    sidebarHeader(words.documents)
                }
            }
        }
        .listStyle(.sidebar)
        .onPreferenceChange(AnchorFrames.self) { store.reviewSidebar = $0 }
        .dropDestination(for: URL.self, isEnabled: true) { urls, _ in
            store.drop(urls)
        }
    }

    /// The sidebar draws headings in a faint ink; these keep the primary one to stay readable.
    private func sidebarHeader(_ title: String) -> some View {
        Text(title).foregroundStyle(.primary)
    }

    private func row(_ title: String, symbol: String, selected: Bool, anchor: String) -> some View {
        Label {
            Text(title).lineLimit(1).truncationMode(.middle)
        } icon: {
            Image(systemName: symbol)
                .anchor(.sidebarIcon(anchor), if: ReviewState.requested != nil)
        }
        .anchor(.systemSelection, if: ReviewState.requested != nil && selected)
    }

    private func icon(_ section: HomeSection) -> String {
        switch section {
        case .library: "books.vertical"
        case .thisDocument: "doc.text"
        }
    }
}

/// The main area: one grouped form for the selected document or library list.
struct HomeContent: View {
    @ObservedObject var store: HomeStore

    var body: some View {
        Group {
            if let model = store.model {
                switch store.section {
                case .library:
                    HomeLibraryBrowser(store: store, homeWords: model.words)
                case .thisDocument: HomeDocumentView(store: store, words: model.words)
                }
            } else if let message = store.messages[store.section] {
                ContentUnavailableView {
                    Label(message, systemImage: "exclamationmark.triangle")
                } actions: {
                    Button(PickerWords.text(.tryAgain)) { Task { await store.load() } }
                }
            } else {
                ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .dropDestination(for: URL.self, isEnabled: true) { urls, _ in
            store.drop(urls)
        }
        .dropDestination(for: String.self, isEnabled: store.section == .library && !store.busy) { strings, _ in
            store.queueFiles(.readIntake(paths: [], text: strings.joined(separator: "\n")))
        }
        .sheet(isPresented: $store.showingMerge, onDismiss: store.resumeFiles) {
            MergeReviewSheet(store: store)
        }
        .sheet(isPresented: $store.addingReference, onDismiss: store.resumeFiles) {
            if let words = store.model?.words {
                IntakeReviewSheet(store: store, words: words).id(store.intake?.revision)
            }
            else { ProgressView().padding() }
        }
        .sheet(isPresented: Binding { store.sharing != nil } set: { if !$0 { store.sharing = nil } }) {
            if let model = store.model { HomeShareSheet(store: store, model: model) }
        }
        .sheet(item: $store.batchReview) { review in
            if let words = store.model?.words {
                ReviewChangesView(store: store, review: review, words: words)
                    .presentationSizing(.fitted)
                    .onPreferenceChange(AnchorFrames.self) { store.reviewSheet = $0 }
            }
        }
    }
}

/// Progress and receipts in a document.
private struct HomeStatusRows: View {
    @ObservedObject var store: HomeStore
    let words: HomeWords
    var body: some View {
        // The Share sheet says itself what it is doing.
        let busy = store.busy && store.sharing == nil
        let message = store.messages[store.section]
        if busy || message != nil || store.receipt != nil || store.savedFiles[store.section] != nil {
            if let result = store.savedFiles[store.section] {
                Section {
                    Text(result.message)
                    ForEach(result.findings.indices, id: \.self) { index in
                        Text(result.findings[index].text)
                    }
                    if let path = result.saved {
                        LabeledContent(URL(fileURLWithPath: path).lastPathComponent) {
                            Button(words.openDocument) { store.openDocument(path) }
                            Button(words.revealFile) { store.reveal(path) }
                        }
                    }
                }
            }
            Section {
                if busy {
                    LabeledContent {
                        if store.job != nil {
                            Button(words.cancel) { store.cancel() }
                                .disabled(store.job?.cancellable == false)
                        }
                    } label: {
                        Label {
                            Text(store.job?.status ?? "")
                        } icon: {
                            ProgressView().controlSize(.small)
                        }
                    }
                }
                if let message {
                    Text(message).textSelection(.enabled)
                }
                if let receipt = store.receipt {
                    LabeledContent {
                        HStack {
                            Button(words.undo, action: store.undoReceipt)
                                .keyboardShortcut("z", modifiers: .command)
                            Button(PickerWords.text(.dismissNotice), systemImage: "xmark", action: store.dismissReceipt)
                                .labelStyle(.iconOnly)
                                .buttonStyle(.borderless)
                        }
                    } label: {
                        Label([words.applied, receipt.text].joined(separator: " "), systemImage: "checkmark.circle")
                    }
                }
            }
        }
    }
}

/// This Document: Needs Attention when something does, each citation in
/// document order, then the bibliography.
private struct HomeDocumentView: View {
    @ObservedObject var store: HomeStore
    let words: HomeWords

    private var report: HomeReport? { store.reports[.thisDocument] }

    private func reviewControls(_ tools: HomeDocumentTools) -> some View {
        let step = store.evidence.flatMap { tools.review.evidence.indices.contains($0) ? tools.review.evidence[$0] : nil }
        let primary = step?.primary ?? tools.review.primary
        return HStack {
            if let previous = step?.previous {
                Button(previous.label) { store.showEvidence(Int(previous.index)) }
            }
            if let next = step?.next {
                Button(next.label) { store.showEvidence(Int(next.index)) }
            }
            switch primary.kind {
            case .reviewNext:
                Button(primary.label) { store.showEvidence(0) }.buttonStyle(.borderedProminent)
            case .recheck:
                Button(primary.label) { store.recheck(tools.path) }.buttonStyle(.borderedProminent)
            case .bibliography:
                Button(primary.label, action: store.copyBibliography).buttonStyle(.borderedProminent)
                    .disabled(store.bibliography == nil)
            case .finding: EmptyView()
            }
        }.disabled(store.busy)
    }

    var body: some View {
        if let report, report.tools == nil, (report.actions ?? []).isEmpty, report.findings.isEmpty, (report.citations ?? []).isEmpty, !store.busy, store.receipt == nil {
            ContentUnavailableView {
                Label(words.noCitations, systemImage: "text.quote")
            } description: {
                if let note = report.note { Text(note) }
            }
        } else {
            Form {
                HomeStatusRows(store: store, words: words)
                if let report {
                    if let tools = report.tools, report.findings.isEmpty {
                        reviewControls(tools)
                    }
                    if let actions = report.actions, !actions.isEmpty {
                        Section {
                            Text(report.message).textSelection(.enabled)
                            ForEach(actions.indices, id: \.self) { index in
                                HomeActionButton(store: store, action: actions[index])
                            }
                        }
                    }
                    if let form = report.form { HomeReportForm(store: store, form: form).id(form) }
                    if let corrections = report.corrections {
                        HomeCorrectionsSection(store: store, corrections: corrections).id(corrections.offer)
                    }
                    if !report.findings.isEmpty {
                        Section {
                            if let action = report.batch, let batch = action.batch {
                                LabeledContent {
                                    HomeActionButton(store: store, action: action)
                                } label: {
                                    Text(batch.name)
                                    Text(batch.entries)
                                }
                                if let review = store.inlineReview() {
                                    ReviewChangesView(store: store, review: review, words: words).id(review.id)
                                }
                            }
                            ForEach(Array(report.findings.enumerated()), id: \.offset) { index, finding in
                                if store.evidence == nil || store.evidence == index {
                                    HomeFindingRow(store: store, index: index, finding: finding, words: words,
                                                   primary: store.evidence == index && report.tools?.review.evidence[index].primary.kind == .finding)
                                }
                            }
                        } header: {
                            HStack {
                                // New works are results, not problems.
                                if report.findings.contains(where: { $0.kind != .newWork }) { Text(words.needsAttention) }
                                Spacer()
                                if let tools = report.tools { reviewControls(tools) }
                            }
                        }
                    }
                    if let citations = report.citations, !citations.isEmpty {
                        Section {
                            ForEach(citations.indices, id: \.self) { HomeCitationRow(store: store, words: words, citation: citations[$0]) }
                        } header: {
                            Text(words.citations)
                        } footer: {
                            if let note = report.note {
                                Text(note).macTextStyle(.caption).foregroundStyle(supportingInk)
                            }
                        }
                    }
                    if report.tools == nil, (report.citations ?? []).isEmpty, let note = report.note {
                        Section { Text(note).macTextStyle(.caption).foregroundStyle(supportingInk) }
                    }
                    HomeBibliographySection(store: store, words: words)
                }
            }
            .formStyle(.grouped)
            .disabled(store.busy && store.job == nil)
        }
    }
}

/// The fields a report asks for. A newer report's form starts from its own values.
private struct HomeReportForm: View {
    @ObservedObject var store: HomeStore
    let form: HomeForm
    @State private var values: [String: String] = [:]
    @FocusState private var focus: String?

    var body: some View {
        Section {
            ForEach(form.fields.filter(\.visible), id: \.id) { field in
                TextField(field.label, text: Binding(get: { values[field.id] ?? field.value }, set: { values[field.id] = $0 }))
                    .focused($focus, equals: field.id)
                    .accessibilityIdentifier("home-form-\(field.id)")
                    .onSubmit(submit)
                if let problem = field.problem { Text(problem).foregroundStyle(.red) }
            }
            Button(form.submit, action: submit)
                .buttonStyle(.borderedProminent)
                .accessibilityIdentifier("home-form-submit")
                .accessibilityHint(form.help)
                .help(form.help)
        }
        .disabled(store.busy)
        .onAppear { focus = form.fields.first { $0.problem != nil }?.id }
    }

    private func submit() {
        store.run(.answered(offer: form.offer, values: form.fields.map {
            RecordValue(id: $0.id, value: values[$0.id] ?? $0.value)
        }))
    }
}

/// Page corrections to tick one by one, and the copy that gets the ticked ones.
private struct HomeCorrectionsSection: View {
    @ObservedObject var store: HomeStore
    let corrections: HomeCorrections
    @State private var chosen: Set<String> = []

    var body: some View {
        Section(corrections.title) {
            ForEach(corrections.rows, id: \.id) { row in
                Toggle(isOn: Binding(get: { chosen.contains(row.id) }, set: { on in
                    if on { chosen.insert(row.id) } else { chosen.remove(row.id) }
                })) {
                    VStack(alignment: .leading) {
                        Text(row.text)
                        Text("− " + row.line.before).font(.callout.monospaced()).foregroundStyle(.secondary)
                        Text("+ " + row.line.after).font(.callout.monospaced())
                        Text(row.location).font(.caption).foregroundStyle(.secondary)
                    }
                }
                .toggleStyle(.checkbox)
                .accessibilityIdentifier("home-correction-\(row.id)")
            }
            Button(corrections.save) {
                store.saveCorrections(corrections, chosen: corrections.rows.map(\.id).filter(chosen.contains))
            }
            .buttonStyle(.borderedProminent)
            .disabled(chosen.isEmpty)
            .accessibilityIdentifier("home-corrections-save")
            .accessibilityHint(corrections.help)
            .help(corrections.help)
        }
        .disabled(store.busy)
    }
}

/// A citation as the document writes it, the work it names, and where it is.
private struct HomeCitationRow: View {
    @ObservedObject var store: HomeStore
    let words: HomeWords
    let citation: HomeCitation

    var body: some View {
        LabeledContent {
            if let item = citation.items.first {
                if citation.items.count == 1 {
                    Button(words.openReference) { store.openReference(item) }.disabled(store.busy)
                } else {
                    Menu(words.openReference) {
                        ForEach(citation.items.indices, id: \.self) { index in
                            let item = citation.items[index]
                            let titles = citation.works ?? []
                            Button(titles.indices.contains(index) ? titles[index] : item.key) { store.openReference(item) }
                        }
                    }
                    .disabled(store.busy)
                }
            }
            Text(citation.place).foregroundStyle(supportingInk).monospacedDigit()
        } label: {
            Text(citation.text).lineLimit(nil)
            if let works = citation.works, !works.isEmpty {
                Text(works.joined(separator: "; ")).foregroundStyle(supportingInk).lineLimit(nil)
            }
            if let revisions = citation.revisions, !revisions.isEmpty {
                Text(revisions.joined(separator: "\n")).lineLimit(nil).textSelection(.enabled)
            }
        }
        .help(citation.text)
    }
}

/// The shown list's bibliography, rendered in the toolbar's style.
private struct HomeBibliographySection: View {
    @ObservedObject var store: HomeStore
    let words: HomeWords

    var body: some View {
        if !store.shownItems.isEmpty {
            Section(words.bibliography) {
                if let text = store.bibliography?.text {
                    Text(text)
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .contextMenu {
                            Button(words.copyBibliography, action: store.copyBibliography)
                            Menu(words.saveBibliography) {
                                Button(words.exportRichText) { store.saveBibliography(rich: true) }
                                    .disabled(store.bibliography?.rtf == nil)
                                Button(words.exportText) { store.saveBibliography(rich: false) }
                            }
                        }
                } else if store.busy {
                    ProgressView().controlSize(.small)
                }
            }
        }
    }
}

struct HomeExportOptions: View {
    let choices: [HomeExport]
    let export: (HomeExport) -> Void

    var body: some View {
        ForEach(choices, id: \.format) { choice in
            Button(choice.label) { export(choice) }
        }
    }
}

struct CitationFormatChoice: View {
    let label: String
    let prompt: String
    let defaultLabel: String?
    @Binding var selection: SettingsCatalogueOption?
    let search: (String) async throws -> [SettingsCatalogueOption]
    @State private var choosing = false
    var body: some View {
        LabeledContent(label) { chooser.fixedSize() }
            .popover(isPresented: $choosing) {
                CitationStyleSearch(prompt: prompt, defaultLabel: defaultLabel, selection: $selection,
                                    search: search, choosing: $choosing)
            }
    }

    private var chooser: some View {
        Button {
            choosing = true
        } label: {
            // A pop-up button's shape: the choice, then its chevrons.
            HStack(spacing: DesignTokens.gapTight) {
                Text(selection?.label ?? defaultLabel ?? PickerWords.text(.choose)).lineLimit(1)
                Image(systemName: "chevron.up.chevron.down").imageScale(.small).foregroundStyle(.secondary)
            }
        }
    }
}

struct CitationStyleSearch: View {
    let prompt: String
    let defaultLabel: String?
    @Binding var selection: SettingsCatalogueOption?
    let search: (String) async throws -> [SettingsCatalogueOption]
    @Binding var choosing: Bool
    @State private var query = ""
    @State private var results: [SettingsCatalogueOption] = []
    @State private var marked: String?
    @State private var failed = false

    var body: some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
            NativeTextField(text: query, focusOnAttach: true, placeholder: prompt,
                            style: .search, command: moveOrChoose, change: { query = $0 })
            if query.isEmpty, let defaultLabel { Button(defaultLabel) { select(nil) } }
            if failed { Text(PickerWords.text(.requestFailed)) }
            else if results.isEmpty && !query.isEmpty { Text(PickerWords.text(.noFormats)) }
            ScrollViewReader { scroll in
                List(results, id: \.id) { style in
                    Button { select(style) } label: {
                        Text(style.label).frame(maxWidth: .infinity, alignment: .leading)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(marked == style.id ? .isSelected : [])
                    .listRowBackground(RoundedRectangle(cornerRadius: DesignTokens.radiusSmall)
                        .fill(marked == style.id ? Color(nsColor: .unemphasizedSelectedContentBackgroundColor) : .clear))
                }
                .listStyle(.plain)
                .onChange(of: marked) { _, next in if let next { scroll.scrollTo(next) } }
            }
        }
        .padding(DesignTokens.gapGroup)
        .frame(width: MacLayout.popoverWidth, height: MacLayout.popoverWidth)
        .task(id: query) {
            do {
                if !query.isEmpty { try await Task.sleep(for: .milliseconds(100)) }
                let options = try await search(query)
                try Task.checkCancellation()
                results = options
                marked = nil
                failed = false
            } catch where !Task.isCancelled {
                failed = true
            } catch {}
        }
    }
    /// The search field keeps the keyboard, as in Settings: the arrows go through the styles and Return takes one.
    private func moveOrChoose(_ command: Selector) -> Bool {
        guard !results.isEmpty else { return false }
        let at = results.firstIndex { $0.id == marked }
        switch command {
        case #selector(NSResponder.moveDown(_:)): marked = results[min((at ?? -1) + 1, results.count - 1)].id
        case #selector(NSResponder.moveUp(_:)): marked = results[max((at ?? 1) - 1, 0)].id
        case #selector(NSResponder.insertNewline(_:)):
            guard let style = at.map({ results[$0] }) ?? (query.isEmpty ? nil : results.first) else { return false }
            select(style)
            return true
        default: return false
        }
        if let style = results.first(where: { $0.id == marked }) {
            AccessibilityNotification.Announcement(style.label).post()
        }
        return true
    }

    private func select(_ style: SettingsCatalogueOption?) {
        selection = style
        choosing = false
    }
}

extension HomeLibraryList {
    var symbol: String {
        switch id {
        case .cited: "quote.opening"
        case .citedSinceOpening: "clock"
        case .addedByAi: "sparkles"
        case .citedIn, .kind: "doc.text"
        case .collection: "folder"
        }
    }
}
