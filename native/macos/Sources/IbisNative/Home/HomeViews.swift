import AppKit
import SwiftUI

/// Library destinations, then open and recent documents.
struct HomeSidebar: View {
    @ObservedObject var store: HomeStore
    @ObservedObject var additions: AiAdditionsObserver

    enum Item: Hashable {
        case document(URL)
        case section(HomeSection)
    }

    private var selection: Binding<Item?> {
        Binding {
            if store.section == .thisDocument {
                return store.document.map { .document(URL(fileURLWithPath: $0.path)) }
            }
            return .section(store.section)
        } set: { item in
            switch item {
            case let .document(url):
                if store.document?.path == url.path { store.select(.thisDocument) } else { store.open(url) }
            case let .section(section): store.select(section)
            case nil: break
            }
        }
    }

    var body: some View {
        List(selection: selection) {
            if let words = store.model?.words {
                Section {
                    ForEach(store.model?.sections.filter { $0.section == .library || $0.section == .cited || $0.section == .addedByAi } ?? [],
                            id: \.section) { item in
                        row(item.title, symbol: icon(item.section), selected: store.section == item.section,
                            anchor: item.section.rawValue)
                            .badge(item.section == .addedByAi ? additions.count : 0)
                            .tag(Item.section(item.section))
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
        case .cited: "clock"
        case .addedByAi: "sparkles"
        }
    }
}

/// The AI additions count for the sidebar badge, read from the one observer.
@MainActor
final class AiAdditionsObserver: ObservableObject {
    @Published private(set) var count = 0
    private var observation: Any?

    init(_ additions: AiAdditions?) {
        observation = additions?.$state.sink { [weak self] state in self?.count = Int(state?.count ?? 0) }
    }
}

/// The main area: one grouped form for the selected document or library list.
struct HomeContent: View {
    @ObservedObject var store: HomeStore

    var body: some View {
        Group {
            if let model = store.model {
                switch store.section {
                case .library: HomeLibraryView(store: store, words: model.words)
                case .thisDocument: HomeDocumentView(store: store, words: model.words)
                case .cited: HomeCitedView(store: store, words: model.words)
                case .addedByAi: HomeAddedByAiView(store: store, additions: store.aiAdditions, words: model.words)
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
        .sheet(isPresented: $store.addingReference, onDismiss: store.lookUpSubmittedReference) {
            if let words = store.model?.words { AddReferenceSheet(store: store, words: words) }
            else { ProgressView().padding() }
        }
        .sheet(isPresented: $store.sharing) {
            if let model = store.model {
                HomeShareSheet(store: store, words: model.words, title: model.words.share)
            } else { ProgressView().padding() }
        }
        .sheet(item: $store.batchReview) { review in
            if let words = store.model?.words {
                ReviewChangesView(store: store, review: review, words: ReviewChangesWords(words))
                    .presentationSizing(.fitted)
                    .onPreferenceChange(AnchorFrames.self) { store.reviewSheet = $0 }
            }
        }
    }
}

/// The Library stays reachable alongside the open document.
private struct HomeLibraryView: View {
    @ObservedObject var store: HomeStore
    let words: HomeWords

    var body: some View {
        Form {
            HomeStatusRows(store: store, words: words)
            if let page = store.libraryPage {
                Section(page.heading) {
                    if let message = page.message {
                        Text(message).foregroundStyle(.secondary)
                    }
                    ForEach(page.fields.indices, id: \.self) { index in
                        let field = page.fields[index]
                        if field.choices.isEmpty {
                            TextField(field.label, text: $store.libraryValues[index])
                        } else {
                            Picker(field.label, selection: $store.libraryValues[index]) {
                                ForEach(field.choices, id: \.self) { choice in
                                    Text(choice).tag(choice)
                                }
                            }
                        }
                    }
                    ForEach(page.buttons.indices, id: \.self) { index in
                        let button = page.buttons[index]
                        Button(button.label) { store.runLibrary(button.command) }
                    }
                    ForEach(page.rows, id: \.id) { row in
                        Toggle(isOn: Binding(
                            get: { store.librarySelection.contains(row.id) },
                            set: { checked in
                                if checked { store.librarySelection.insert(row.id) }
                                else { store.librarySelection.remove(row.id) }
                            }
                        )) {
                            VStack(alignment: .leading) {
                                Text(row.title)
                                if !row.detail.isEmpty {
                                    Text(row.detail).foregroundStyle(.secondary)
                                }
                            }
                        }
                        .toggleStyle(.checkbox)
                    }
                }
                .disabled(store.libraryBusy)
            }
            Section(words.library) {
                if store.syncPending, let review = store.reviewSync {
                    Button(PickerWords.text(.syncAlertTitle), action: review)
                }
                if let overview = store.overview {
                    LabeledContent {
                        if let references = overview.references { Text(references) }
                    } label: {
                        Text(overview.name)
                        if !overview.kind.isEmpty {
                            Text(overview.path ?? overview.kind).truncationMode(.middle).lineLimit(1)
                        }
                    }
                    .help(overview.path ?? overview.kind)
                    if let problem = overview.problem {
                        Label(problem, systemImage: "exclamationmark.triangle").foregroundStyle(.secondary)
                    } else {
                        LabeledContent {
                            HStack {
                                HomeActionList(store: store, actions: overview.actions)
                            }
                        } label: {
                            Text(overview.checked)
                        }
                    }
                } else {
                    ProgressView().controlSize(.small)
                }
                if let review = store.inlineReview() {
                    ReviewChangesView(store: store, review: review, words: ReviewChangesWords(words)).id(review.id)
                }
            }
            if let page = store.overview?.page {
                LibraryBrowser(store: store, words: words, page: page)
                    .disabled(store.busy)
            }
            if let findings = store.reports[.library]?.findings, !findings.isEmpty {
                Section(words.needsAttention) {
                    ForEach(Array(findings.enumerated()), id: \.offset) { index, finding in
                        HomeFindingRow(store: store, index: index, finding: finding, words: words)
                    }
                }
            }
            Section {
                ForEach(store.sidebarDocuments, id: \.self) { url in
                    Button {
                        _ = store.open(url)
                    } label: {
                        Label(url.lastPathComponent, systemImage: "doc.text")
                    }
                    .buttonStyle(.plain)
                    .help(url.path)
                }
                Button(words.chooseDocument, action: store.chooseDocument)
            } header: {
                Text(words.documents)
            } footer: {
                Text(words.dropDocument).macTextStyle(.caption).foregroundStyle(supportingInk)
            }
        }
        .formStyle(.grouped)
    }
}

private struct LibraryBrowser: View {
    @ObservedObject var store: HomeStore
    let words: HomeWords
    let page: HomeBrowsePage
    @State private var search = ""

    private func browse(_ offset: UInt64, _ item: ItemRef? = nil) {
        store.readOverview(HomeLibraryQuery(offset: offset, selected: item, text: page.query.text, year: page.query.year))
    }

    var body: some View {
        Section {
            TextField(words.searchReferences, text: $search)
                .textFieldStyle(.roundedBorder)
                .onChange(of: page.query.text, initial: true) { _, text in search = text }
                .onSubmit {
                    store.readOverview(HomeLibraryQuery(offset: 0, selected: nil, text: search, year: page.query.year))
                }
            Picker(words.year, selection: Binding(get: { page.query.year }, set: { year in
                store.readOverview(HomeLibraryQuery(offset: 0, selected: nil, text: search, year: year))
            })) {
                Text(words.allReferences).tag(String?.none)
                ForEach(page.years, id: \.self) { year in Text(year).tag(Optional(year)) }
            }
            HStack {
                Text(page.matches)
                Spacer()
                Button(words.previous) { if let offset = page.previous { browse(offset) } }
                    .disabled(page.previous == nil)
                Button(words.next) { if let offset = page.next { browse(offset) } }
                    .disabled(page.next == nil)
            }
            ForEach(page.rows, id: \.item) { row in
                let selected = page.query.selected == row.item
                Button { browse(page.query.offset, row.item) } label: {
                    VStack(alignment: .leading) {
                        Text(row.title)
                        if !row.byline.isEmpty { Text(row.byline).foregroundStyle(.secondary) }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityHint(words.peek)
                .accessibilityAddTraits(selected ? .isSelected : [])
                if selected, let peek = page.peek {
                    VStack(alignment: .leading) {
                        Text(words.peek).font(.headline)
                        Text(peek).textSelection(.enabled)
                        HStack { HomeActionList(store: store, actions: page.actions) }
                    }
                }
            }
        }
    }
}

/// The section every form starts with while there is something to say: a
/// running job, a message, the Undo receipt of the last change.
private struct HomeStatusRows: View {
    @ObservedObject var store: HomeStore
    let words: HomeWords
    /// Off where an empty state says the message instead.
    var showsMessage = true

    private var message: String? { showsMessage ? store.messages[store.section] : nil }

    var body: some View {
        if store.busy || message != nil || store.receipt != nil || store.savedFiles[store.section] != nil {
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
                if store.busy {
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
                            Button(PickerWords.text(.closeWindow), systemImage: "xmark", action: store.dismissReceipt)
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

    var body: some View {
        if let report, report.tools != nil, report.findings.isEmpty, (report.citations ?? []).isEmpty, !store.busy, store.receipt == nil {
            ContentUnavailableView {
                Label(words.noCitations, systemImage: "text.quote")
            } description: {
                if let note = report.note { Text(note) }
            }
        } else {
            Form {
                HomeStatusRows(store: store, words: words)
                if let report {
                    if !report.findings.isEmpty {
                        Section(words.needsAttention) {
                            if let action = report.batch, case let .add(entries, file, _) = action.target {
                                LabeledContent {
                                    HomeActionButton(store: store, action: action)
                                } label: {
                                    Text(URL(fileURLWithPath: file).lastPathComponent)
                                    Text(entries.map(\.key).joined(separator: ", "))
                                }
                                if let review = store.inlineReview() {
                                    ReviewChangesView(store: store, review: review, words: ReviewChangesWords(words)).id(review.id)
                                }
                            }
                            ForEach(Array(report.findings.enumerated()), id: \.offset) { index, finding in
                                HomeFindingRow(store: store, index: index, finding: finding, words: words)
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
                    HomeBibliographySection(store: store, words: words)
                }
            }
            .formStyle(.grouped)
            .disabled(store.busy && store.job == nil)
        }
    }
}

/// A citation as the document writes it, the work it names, and where it is.
private struct HomeCitationRow: View {
    let store: HomeStore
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
            Text(citation.text).lineLimit(1).truncationMode(.tail)
            if let works = citation.works, !works.isEmpty {
                Text(works.joined(separator: "; ")).foregroundStyle(supportingInk).lineLimit(1)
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

/// Added by AI: what assistants added, to keep or remove, with the same row
/// and badge as Review Changes.
private struct HomeAddedByAiView: View {
    @ObservedObject var store: HomeStore
    let additions: AiAdditions?
    let words: HomeWords

    var body: some View {
        if let additions { HomeAddedByAiList(additions: additions, words: words) }
    }
}

private struct HomeAddedByAiList: View {
    @ObservedObject var additions: AiAdditions
    let words: HomeWords

    var body: some View {
        if let state = additions.state, state.unreviewed.isEmpty, additions.problem == nil,
           state.previous == nil, state.next == nil, !state.authorizeZotero {
            ContentUnavailableView(state.label, systemImage: "sparkles")
        } else {
            Form {
                if let state = additions.state {
                    Section {
                        LabeledContent(state.label) {
                            if !state.unreviewed.isEmpty {
                                Button(PickerWords.text(.aiKeepAll)) { additions.review(.keepAll) }
                            }
                        }
                        if let problem = additions.problem { Text(problem) }
                    }
                    if !state.unreviewed.isEmpty {
                        Section(words.reviewChanges) {
                            ForEach(state.unreviewed, id: \.id) { entry in
                                LabeledContent {
                                    HStack {
                                        Button(PickerWords.text(.aiKeep)) { additions.review(.keep(id: entry.id)) }
                                        Button(PickerWords.text(.aiRemove), role: .destructive) {
                                            additions.review(.remove(id: entry.id))
                                        }
                                    }
                                } label: {
                                    HStack(alignment: .firstTextBaseline) {
                                        ChangeBadge(kind: .added, label: words.changeAdded)
                                        VStack(alignment: .leading) {
                                            Text(entry.title).lineLimit(1)
                                            Text([entry.app, entry.library].joined(separator: " · "))
                                                .foregroundStyle(supportingInk)
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if state.previous != nil || state.next != nil || state.authorizeZotero {
                        Section {
                            HStack {
                                if let previous = state.previous {
                                    Button(PickerWords.text(.aiReviewPrevious)) { additions.page(previous) }
                                }
                                if let next = state.next {
                                    Button(PickerWords.text(.aiReviewNext)) { additions.page(next) }
                                }
                                Spacer()
                                if state.authorizeZotero {
                                    Button(PickerWords.text(.aiAuthorizeZotero)) { additions.authorizeZotero() }
                                }
                            }
                        }
                    }
                }
            }
            .formStyle(.grouped)
            .disabled(additions.busy)
        }
    }
}

private struct AddReferenceSheet: View {
    @ObservedObject var store: HomeStore
    let words: HomeWords
    @FocusState private var inputFocused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
            Text(words.addReference).font(.headline)
            if let target = store.referenceTarget { Text(target) }
            TextField(words.referenceInput, text: $store.referenceInput, axis: .vertical)
                .lineLimit(3...6)
                .focused($inputFocused)
            if store.busy { ProgressView().controlSize(.small) }
            HStack {
                if store.referenceTarget == nil { Button(words.startReferences) { store.startReferences() } }
                Spacer()
                Button(words.cancel) { store.addingReference = false }.keyboardShortcut(.cancelAction)
                Button(words.addReference, action: store.submitReference)
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
                    .disabled(store.referenceInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    .anchor(.systemButton, if: ReviewState.requested != nil)
            }
        }
        .defaultFocus($inputFocused, true)
        .disabled(store.busy)
        .padding(DesignTokens.gapSection)
        .frame(width: MacLayout.sheetSize.width)
        .onPreferenceChange(AnchorFrames.self) { store.reviewSheet = $0 }
        .interactiveDismissDisabled(store.busy)
    }
}

private struct HomeCitedView: View {
    private struct Search: Equatable {
        let query: String
        let revision: UInt64
    }

    @ObservedObject var store: HomeStore
    let words: HomeWords
    @State private var query = ""
    @State private var completed = ""
    @State private var matches: [LibraryReferenceMatch] = []
    @State private var failure: String?

    private var searching: Bool { !query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
    private var hasLibraryActions: Bool { store.overview?.actions.isEmpty == false }

    var body: some View {
        Form {
            HomeStatusRows(store: store, words: words,
                           showsMessage: searching || !store.groups.isEmpty || hasLibraryActions)
            Section {
                HStack {
                    NativeTextField(text: query, placeholder: PickerWords.text(.search), style: .search,
                                    change: { query = $0 })
                    if !searching {
                        Picker(words.history, selection: Binding(get: { store.citedSinceOpening }, set: store.showCited)) {
                            Text(words.historyAll).tag(false)
                            Text(words.historySinceOpening).tag(true)
                        }
                        .labelsHidden()
                        .pickerStyle(.menu)
                        .fixedSize()
                        .disabled(store.busy)
                    }
                }
                if let overview = store.overview, !overview.actions.isEmpty {
                    LabeledContent {
                        HStack {
                            HomeActionList(store: store, actions: overview.actions)
                        }
                    } label: {
                        Label(overview.name, systemImage: "books.vertical")
                    }
                }
                if let review = store.inlineReview() {
                    ReviewChangesView(store: store, review: review, words: ReviewChangesWords(words)).id(review.id)
                }
            }
            if let report = store.reports[.cited] {
                Section {
                    Text(report.message).textSelection(.enabled)
                    ForEach(Array(report.findings.enumerated()), id: \.offset) { index, finding in
                        HomeFindingRow(store: store, index: index, finding: finding, words: words)
                    }
                    if let note = report.note {
                        Text(note).macTextStyle(.caption).foregroundStyle(supportingInk)
                    }
                }
            }
            if !searching {
                ForEach(Array(store.groups.enumerated()), id: \.offset) { _, group in
                    Section {
                        ForEach(group.references, id: \.item) { reference in
                            referenceRow(reference.item, title: reference.title, app: group.app, byline: "")
                        }
                    } header: {
                        HStack {
                            Text(group.title)
                            Spacer()
                            Menu(words.exportReferences) { exportButtons(group.references.map(\.item)) }
                                .menuStyle(.button).buttonStyle(.borderless).fixedSize()
                        }
                    }
                }
                HomeBibliographySection(store: store, words: words)
            } else if completed == query {
                if let failure {
                    Section { Text(failure) }
                } else if matches.isEmpty {
                    ContentUnavailableView.search(text: query)
                } else {
                    Section {
                        ForEach(matches, id: \.item) { reference in
                            let display = reference.display
                            let byline = ([display.byline] + display.matchReasons).filter { !$0.isEmpty }
                                .joined(separator: " · ")
                            referenceRow(reference.item, title: display.title, app: nil, byline: byline)
                        }
                    }
                }
            }
        }
        .formStyle(.grouped)
        .overlay {
            if !hasLibraryActions, !searching, store.groups.isEmpty, !store.busy,
               let message = store.messages[.cited] {
                ContentUnavailableView(message, systemImage: "clock")
            }
        }
        .task(id: Search(query: query, revision: store.referenceRevision)) {
            let current = query
            guard !current.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
            do {
                try await Task.sleep(for: .milliseconds(80))
                let found = try await store.searchReferences(current)
                guard !Task.isCancelled else { return }
                matches = found
                failure = nil
                completed = current
            } catch {
                guard !Task.isCancelled else { return }
                failure = error.localizedDescription
                completed = current
            }
        }
    }

    private func referenceRow(_ item: ItemRef, title: String, app: String?, byline: String) -> some View {
        LabeledContent {
            HStack {
                Button(words.recopy) { store.copy([item], app: app) }.disabled(store.busy)
                Menu {
                    Button(words.openReference) { store.openReference(item) }
                    Button(PickerWords.text(.previewOpen)) { store.openPreview?(item) }
                    exportButtons([item])
                } label: {
                    Label(PickerWords.text(.actionsTitle), systemImage: "ellipsis.circle")
                }
                .labelStyle(.iconOnly)
                .menuStyle(.button)
                .buttonStyle(.borderless)
                .menuIndicator(.hidden)
                .fixedSize()
            }
        } label: {
            Text(title).lineLimit(1)
            if !byline.isEmpty { Text(byline).foregroundStyle(supportingInk).lineLimit(1) }
        }
    }

    @ViewBuilder private func exportButtons(_ items: [ItemRef]) -> some View {
        HomeExportOptions(choices: store.model?.exports ?? []) { store.exportReferences(items, choice: $0) }
    }
}

/// Share, from the toolbar: a pack of references or of the document.
private struct HomeShareSheet: View {
    @ObservedObject var store: HomeStore
    let words: HomeWords
    let title: String

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(title)
                .macTextStyle(.headline)
                .accessibilityAddTraits(.isHeader)
                .padding(.horizontal, DesignTokens.gapPage)
                .padding(.top, DesignTokens.gapSection)
            Form {
                HomeShareView(store: store, words: words)
                if let pack = store.reviewedPack {
                    Section(words.reviewPack) {
                        LabeledContent(pack.filename, value: pack.summary)
                        ForEach(pack.titles.indices, id: \.self) { Text(pack.titles[$0]) }
                        ForEach(pack.files.indices, id: \.self) { Text(pack.files[$0]).textSelection(.enabled) }
                        ForEach(pack.exclusions.indices, id: \.self) { Text(pack.exclusions[$0]) }
                        if !pack.exclusions.isEmpty, !store.acceptedExclusions {
                            Button(words.continueWithoutFiles) { store.acceptedExclusions = true }
                                .disabled(store.busy)
                        }
                        if let ready = store.handoffPack {
                            let url = URL(fileURLWithPath: ready.path)
                            HStack {
                                HomePackFile(url: url)
                                HomeShareButton(label: words.sharePack, url: url)
                                Button(words.revealFile) { store.reveal(ready.path) }
                            }
                        }
                    }
                }
                if let pack = store.handoffPack {
                    ForEach(pack.uploads, id: \.self) { offer in
                        DisclosureGroup(offer.destination) {
                            Text(offer.review).textSelection(.enabled)
                            if store.uploadConfirmation(for: offer) != nil {
                                Button(offer.label) { store.upload(offer) }
                            }
                        }
                    }
                }
                if let report = store.uploadReport {
                    Section {
                        Text(report.message).textSelection(.enabled)
                        if let link = report.link, let url = URL(string: link), url.scheme == "https" {
                            Link(words.openUpload, destination: url)
                        }
                    }
                }
                if let message = store.uploadMessage {
                    Section { Text(message).textSelection(.enabled) }
                }
            }
            .formStyle(.grouped)
            .clipped()
            Divider()
            HStack(spacing: DesignTokens.gapRelated) {
                if store.busy { ProgressView().controlSize(.small) }
                Spacer()
                Button(words.cancel) { store.sharing = false }
                    .keyboardShortcut(.cancelAction)
                    .disabled(store.busy)
                Button(words.savePack) { store.savePack() }
                    .disabled(store.handoffPack == nil)
                // Return copies: the quickest way into a chat, an email or a folder.
                Button(words.copyPack) { store.copyPack() }
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
                    .disabled(store.handoffPack == nil)
            }
            .padding(DesignTokens.gapSection)
        }
        // Shorter than the window, so the buttons stay on screen.
        .frame(width: MacLayout.sheetSize.width, height: MacLayout.sheetSize.height)
        .interactiveDismissDisabled(store.busy)
        .onChange(of: store.needsPackPreview, initial: true) { _, needed in
            if needed { store.preparePack() }
        }
    }
}

private struct HomeShareView: View {
    @ObservedObject var store: HomeStore
    let words: HomeWords

    var body: some View {
        let alternatives = store.alternativePackSources
        Section {
            if let title = store.packTitle { Text(title).font(.headline) }
            if store.packSource == nil {
                Button(words.chooseReferences, action: store.openPicker)
            } else if !alternatives.isEmpty {
                Menu(words.changeSelection) {
                    ForEach(alternatives.indices, id: \.self) { index in
                        let option = alternatives[index]
                        Button(option.title) { store.changePackSource(option.source, title: option.title) }
                    }
                }
            }
            if let message = store.packMessage {
                Text(message)
                if store.packSource != nil, store.reviewedPack == nil {
                    Button(words.reviewPack, action: store.preparePack)
                }
            }
            CitationFormatChoice(label: words.citationStyle, prompt: words.searchStyles,
                                 defaultLabel: words.defaultStyle, selection: $store.packStyle,
                                 search: store.citationStyles)
        }
        .disabled(store.busy)
        Section {
            Toggle(words.packNumbered, isOn: $store.numbered)
            Toggle(words.includePdfs, isOn: $store.includeAttachments)
            Toggle(words.includeReferenceFiles, isOn: $store.includeReferenceFiles)
            Picker(words.packFormat, selection: $store.packFolder) {
                Text(words.packZip).tag(false)
                Text(words.packFolder).tag(true)
            }
        } footer: {
            Text(store.packIsText ? words.copyHintText : words.copyHintFiles)
                .foregroundStyle(.secondary)
        }
        .disabled(store.busy)
        if let folders = store.model?.cloudFolders, !folders.isEmpty {
            Section {
                Menu(words.shareLink) {
                    ForEach(folders, id: \.path) { folder in
                        Button(folder.name) { store.shareLink(in: folder) }
                    }
                }
                .disabled(store.handoffPack == nil)
            } footer: {
                Text(words.shareLinkHelp).foregroundStyle(.secondary)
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
    @State private var query = ""
    @State private var results: [SettingsCatalogueOption] = []
    @State private var failed = false

    /// In a toolbar the button stands alone, with the label as its tooltip.
    var compact = false

    var body: some View {
        Group {
            if compact {
                chooser.fixedSize().help(label)
            } else {
                // The row spans the form; only its button keeps its own width.
                LabeledContent(label) { chooser.fixedSize() }
            }
        }
        .popover(isPresented: $choosing) {
            VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
                NativeTextField(text: query, focusOnAttach: true, placeholder: prompt,
                                style: .search, change: { query = $0 })
                if query.isEmpty, let defaultLabel { Button(defaultLabel) { select(nil) } }
                if failed { Text(PickerWords.text(.requestFailed)) }
                else if results.isEmpty && !query.isEmpty { Text(PickerWords.text(.noFormats)) }
                List(results, id: \.id) { style in
                    Button { select(style) } label: {
                        Text(style.label).frame(maxWidth: .infinity, alignment: .leading)
                    }
                    .buttonStyle(.plain)
                }
                .listStyle(.plain)
            }
            .padding(DesignTokens.gapGroup)
            .frame(width: MacLayout.popoverWidth, height: MacLayout.popoverWidth)
            .task(id: query) {
                do {
                    if !query.isEmpty { try await Task.sleep(for: .milliseconds(100)) }
                    let options = try await search(query)
                    try Task.checkCancellation()
                    results = options
                    failed = false
                } catch where !Task.isCancelled {
                    failed = true
                } catch {}
            }
        }
    }

    private var chooser: some View {
        Button {
            query = ""
            choosing = true
        } label: {
            // A pop-up button's shape: the choice, then its chevrons.
            HStack(spacing: DesignTokens.gapTight) {
                Text(selection?.label ?? defaultLabel ?? PickerWords.text(.choose)).lineLimit(1)
                Image(systemName: "chevron.up.chevron.down").imageScale(.small).foregroundStyle(.secondary)
            }
        }
    }

    private func select(_ style: SettingsCatalogueOption?) {
        selection = style
        choosing = false
    }
}

/// The saved pack as Finder draws it: drag it into Mail, Messages or a folder.
private struct HomePackFile: View {
    let url: URL

    var body: some View {
        Image(nsImage: NSWorkspace.shared.icon(forFile: url.path))
            .resizable()
            .frame(width: MacLayout.iconWidth, height: MacLayout.iconWidth)
            .help(url.lastPathComponent)
            .onDrag { NSItemProvider(contentsOf: url) ?? NSItemProvider() }
            .accessibilityLabel(url.lastPathComponent)
    }
}

private struct HomeShareButton: NSViewRepresentable {
    let label: String
    let url: URL

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeNSView(context: Context) -> NSButton {
        let button = NSButton(title: label, target: context.coordinator, action: #selector(Coordinator.show(_:)))
        button.image = NSImage(systemSymbolName: "square.and.arrow.up", accessibilityDescription: nil)
        button.imagePosition = .imageLeading
        button.bezelStyle = .rounded
        return button
    }

    func updateNSView(_ button: NSButton, context: Context) {
        button.title = label
        context.coordinator.url = url
    }

    @MainActor final class Coordinator: NSObject {
        var url: URL?
        private let picker = FileSharingPicker()

        @objc func show(_ sender: NSButton) {
            guard let url else { return }
            picker.show(url, relativeTo: sender.bounds, of: sender)
        }
    }
}
