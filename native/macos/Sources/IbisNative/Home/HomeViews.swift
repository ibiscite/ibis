import AppKit
import SwiftUI

/// Library destinations, then open and recent documents.
struct HomeSidebar: View {
    @ObservedObject var store: HomeStore

    enum Item: Hashable {
        case document(URL)
        case section(HomeSection)
        case list(HomeLibraryListId)
        case checkLibrary
    }

    // Per-document lists can run to hundreds. Keep those in Filter and Sort.
    private var sidebarLists: [HomeLibraryList] {
        (store.library?.lists ?? []).filter { list in
            switch list.id {
            case .citedIn, .collection, .kind, .tag: false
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
            if store.showingLibraryCheck { return .checkLibrary }
            if let id = store.libraryFilters.list, sidebarLists.contains(where: { $0.id == id }) { return .list(id) }
            return .section(store.section)
        } set: { item in
            switch item {
            case let .document(url):
                if store.document?.path == url.path { store.select(.thisDocument) } else { store.open(url) }
            case .section(.library):
                if store.showingLibraryCheck { store.leaveLibraryCheck(restoreFocus: true) }
                else { store.visitLibrary(nil) }
            case let .list(id): store.visitLibrary(id)
            case .checkLibrary:
                if !store.showingLibraryCheck, let action = store.overview?.actions.first(where: { $0.isLibraryReport }) {
                    store.perform(action)
                }
            case let .section(section): store.select(section)
            case nil: break
            }
        }
    }

    var body: some View {
        List(selection: selection) {
            if store.model != nil {
                if let library = store.model?.sections.first(where: { $0.section == .library }) {
                    row(library.title, symbol: icon(.library), selected: selection.wrappedValue == .section(.library),
                        anchor: HomeSection.library.rawValue)
                        .tag(Item.section(.library))
                    ForEach(sidebarLists, id: \.id) { list in
                        row(list.title, symbol: list.symbol, selected: selection.wrappedValue == .list(list.id),
                            anchor: list.symbol)
                            .help(list.title)
                            .badge(Int(clamping: list.count))
                            .tag(Item.list(list.id))
                    }
                    if let check = store.overview?.actions.first(where: { $0.isLibraryReport }) {
                        row(check.label, symbol: "checklist", selected: store.showingLibraryCheck,
                            anchor: check.labelId)
                            .tag(Item.checkLibrary)
                            .help(check.help)
                            .accessibilityIdentifier(check.labelId)
                            .disabled(store.busy || store.libraryLoading || store.libraryReadError != nil)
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
                        Label(SettingsDeclaration.text("home-choose-document"), systemImage: "plus")
                    }
                    .buttonStyle(.plain)
                    .selectionDisabled()
                } header: {
                    sidebarHeader(SettingsDeclaration.text("home-documents"))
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
            if store.model != nil {
                let browsing = store.section == .library && !store.showingLibraryCheck
                ZStack {
                    HomeLibraryBrowser(store: store)
                        .opacity(browsing ? 1 : 0)
                        .disabled(!browsing)
                        .allowsHitTesting(browsing)
                        .accessibilityHidden(!browsing)
                    if store.section == .thisDocument {
                        HomeDocumentView(store: store)
                    } else if store.showingLibraryCheck {
                        HomeCheckResults(store: store)
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                            .background(.background)
                    }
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
        .dropDestination(for: String.self, isEnabled: store.section == .library && !store.showingLibraryCheck && !store.busy) { strings, _ in
            store.queueFiles(.readIntake(paths: [], text: strings.joined(separator: "\n")))
        }
        .sheet(isPresented: $store.showingSheet, onDismiss: store.resumeFiles) {
            if let card = store.card { HomeCardView(store: store, card: card).id(card.base).saysWhenHeld() }
            else if store.addingReference, store.model != nil { AddReferenceSheet(store: store).saysWhenHeld() }
            else { ProgressView().padding() }
        }
        .sheet(item: $store.batchReview) { review in
            if store.model != nil {
                ReviewChangesView(store: store, review: review)
                    .presentationSizing(.fitted)
                    .onPreferenceChange(AnchorFrames.self) { store.reviewSheet = $0 }
            }
        }
    }
}

/// Progress and receipts in a document.
private struct HomeStatusRows: View {
    @ObservedObject var store: HomeStore
    var body: some View {
        // The Share sheet says itself what it is doing.
        let busy = store.busy && !store.showingSheet && !store.refreshing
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
                            Button(SettingsDeclaration.text("home-open-document")) { store.openDocument(path) }
                            Button(SettingsDeclaration.text("home-reveal-file")) { store.reveal(path) }
                        }
                    }
                }
            }
            Section {
                if busy {
                    LabeledContent {
                        if store.job != nil {
                            Button(SettingsDeclaration.text("home-cancel")) { store.cancel() }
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
                            Button(SettingsDeclaration.text("picker-undo"), action: store.undoReceipt)
                                .keyboardShortcut("z", modifiers: .command)
                            Button(PickerWords.text(.dismissNotice), systemImage: "xmark", action: store.dismissReceipt)
                                .labelStyle(.iconOnly)
                                .buttonStyle(.borderless)
                        }
                    } label: {
                        Label([SettingsDeclaration.text("home-applied"), receipt.text].joined(separator: " "), systemImage: "checkmark.circle")
                    }
                }
            }
        }
    }
}

/// This Document: actionable findings, the citation inventory, and the bibliography.
private struct HomeDocumentView: View {
    @ObservedObject var store: HomeStore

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
            if primary.kind != .finding {
                Button(primary.label) {
                    switch primary.kind {
                    case .reviewNext: store.showEvidence(0)
                    case .recheck: store.recheck(tools.path)
                    case .bibliography: store.copyBibliography()
                    case .finding: break
                    }
                }
                .primaryActionStyle()
                .disabled(primary.kind == .bibliography && store.bibliography == nil)
            }
        }.disabled(store.busy)
    }

    var body: some View {
        if let report, report.tools == nil, report.form == nil, report.card == nil,
           (report.actions ?? []).isEmpty, report.findings.isEmpty, (report.citations ?? []).isEmpty,
           !store.busy, store.receipt == nil {
            ContentUnavailableView {
                Label(SettingsDeclaration.text("home-document-no-citations"), systemImage: "text.quote")
            } description: {
                Text(report.message)
                if let note = report.note, note != report.message { Text(note) }
            }
        } else {
            Form {
                HomeStatusRows(store: store)
                if let report {
                    if report.findings.isEmpty {
                        HStack {
                            Text(report.message).font(.headline).textSelection(.enabled)
                            if let tools = report.tools {
                                Spacer()
                                reviewControls(tools)
                            }
                        }
                    }
                    if let actions = report.actions, !actions.isEmpty {
                        Section {
                            ForEach(actions.indices, id: \.self) { index in
                                HomeActionButton(store: store, action: actions[index])
                            }
                        }
                    }
                    if let form = report.form { HomeReportForm(store: store, form: form).id(form) }
                    if let original = report.card {
                        let card = store.reportCard ?? original
                        HomeCardView(store: store, card: card, inline: true).id(card.base)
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
                                    ReviewChangesView(store: store, review: review).id(review.id)
                                }
                            }
                            ForEach(Array(report.findings.enumerated()), id: \.offset) { index, finding in
                                if store.evidence == nil || store.evidence == index {
                                    let steps = report.tools?.review.evidence ?? []
                                    HomeFindingRow(store: store, index: index, finding: finding,
                                                   primary: store.evidence == index && steps.indices.contains(index)
                                                       && steps[index].primary.kind == .finding)
                                }
                            }
                        } header: {
                            HStack {
                                VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                                    if report.findings.contains(where: { $0.kind != .newWork }) {
                                        Text(SettingsDeclaration.text("home-needs-attention"))
                                            .font(.title3.bold()).accessibilityAddTraits(.isHeader)
                                    }
                                    Text(report.message).font(.callout).foregroundStyle(supportingInk)
                                        .textSelection(.enabled)
                                }
                                Spacer()
                                if let tools = report.tools { reviewControls(tools) }
                            }
                        }
                    }
                    if let citations = report.citations, !citations.isEmpty {
                        let title = SettingsDeclaration.text("home-citations")
                        let disclose = report.findings.contains { $0.kind == .citation }
                        let rows = ForEach(citations.indices, id: \.self) { HomeCitationRow(store: store, citation: citations[$0]) }
                        Section {
                            if disclose { DisclosureGroup(title) { rows } }
                            else { rows }
                        } header: {
                            if !disclose {
                                Text(title).font(.title3.bold()).accessibilityAddTraits(.isHeader)
                            }
                        } footer: {
                            if let note = report.note {
                                Text(note).macTextStyle(.callout).foregroundStyle(supportingInk)
                            }
                        }
                    }
                    if report.tools == nil, (report.citations ?? []).isEmpty, let note = report.note {
                        Section { Text(note).macTextStyle(.callout).foregroundStyle(supportingInk) }
                    }
                    HomeBibliographySection(store: store)
                }
            }
            .formStyle(.grouped)
            .disabled(store.busy && store.job == nil && !store.refreshing)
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
                .primaryActionStyle()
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

/// A citation as the document writes it, the work it names, and where it is.
private struct HomeCitationRow: View {
    @ObservedObject var store: HomeStore
    let citation: HomeCitation

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: DesignTokens.gapGroup) {
            Text(citation.place).font(.callout.monospacedDigit()).foregroundStyle(supportingInk)
                .frame(minWidth: 48, alignment: .leading)
            VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                Text(citation.text).fontWeight(.medium).textSelection(.enabled)
                if let works = citation.works, !works.isEmpty {
                    Text(works.joined(separator: " · ")).font(.callout).foregroundStyle(supportingInk)
                }
                if let revisions = citation.revisions, !revisions.isEmpty {
                    Text(revisions.joined(separator: "\n")).textSelection(.enabled)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if let item = citation.items.first {
                let open = SettingsDeclaration.text("home-open-reference")
                if citation.items.count == 1 {
                    Button(open, systemImage: "arrow.up.forward.square") { store.openReference(item) }
                        .labelStyle(.iconOnly).buttonStyle(.borderless).help(open)
                        .accessibilityHint(citation.text).disabled(store.busy)
                } else {
                    Menu(open) {
                        ForEach(citation.items.indices, id: \.self) { index in
                            let item = citation.items[index]
                            let titles = citation.works ?? []
                            Button(titles.indices.contains(index) ? titles[index] : item.key) { store.openReference(item) }
                        }
                    }
                    .disabled(store.busy)
                }
            }
        }
        .padding(.vertical, DesignTokens.gapTight)
    }
}

/// The shown list's bibliography, rendered in the toolbar's style.
private struct HomeBibliographySection: View {
    @ObservedObject var store: HomeStore

    var body: some View {
        if !store.shownItems.isEmpty {
            Section {
                if let text = store.bibliography?.text {
                    Text(text)
                        .font(.system(.body, design: .serif))
                        .lineSpacing(DesignTokens.gapTight)
                        .padding(.vertical, DesignTokens.gapRelated)
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .contextMenu {
                            Button(SettingsDeclaration.text("session-copy"), action: store.copyBibliography)
                            Button(SettingsDeclaration.text("home-save-bibliography"), action: store.saveBibliography)
                                .disabled(!store.canShareShown)
                        }
                } else if store.busy {
                    ProgressView().controlSize(.small)
                }
            } header: {
                HStack {
                    Text(SettingsDeclaration.text("settings-project-bibliography"))
                        .font(.title3.bold()).accessibilityAddTraits(.isHeader)
                    Spacer()
                    Button(SettingsDeclaration.text("home-save-bibliography"), systemImage: "square.and.arrow.down",
                           action: store.saveBibliography)
                        .disabled(!store.canShareShown)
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
                            command: moveOrChoose, change: { query = $0 })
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
        case .tag: "tag"
        }
    }
}
