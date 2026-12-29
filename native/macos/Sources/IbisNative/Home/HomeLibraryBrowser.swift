import SwiftUI

/// The Library: one list that fills the window. A reference's details, or what
/// Check Library found, stand beside it while they are wanted.
struct HomeLibraryBrowser: View {
    @ObservedObject var store: HomeStore
    let homeWords: HomeWords
    @State private var removal: HomeLibraryRow?
    @FocusState private var listFocused: Bool
    @Environment(\.dynamicTypeSize) private var size
    @State private var noticeHeight: CGFloat = 0

    var body: some View {
        if let library = store.library {
            GeometryReader { space in
                let narrow = MacLayout.needsBack(space.size.width, large: size > .large)
                HStack(spacing: 0) {
                    if !narrow || store.libraryPane == nil {
                        browser(library)
                            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                            .overlay(alignment: .bottom) {
                                notices
                                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { noticeHeight = $0 }
                            }
                    }
                    if store.libraryPane != nil {
                        if !narrow { Divider() }
                        VStack(alignment: .leading) {
                            if narrow {
                                Button(library.words.back, systemImage: "chevron.backward") { store.libraryPane = nil }
                                    .padding([.top, .horizontal])
                            }
                            if store.libraryPane == .check {
                                HomeCheckResults(store: store, words: homeWords)
                            } else if let row = library.selected, row.item == store.librarySelection || store.libraryLoading {
                                details(row, library).id(row.item)
                            } else { ProgressView() }
                        }
                        .frame(width: narrow ? nil : min(360, space.size.width - MacLayout.homeListMinimum - 1))
                        .frame(maxHeight: .infinity, alignment: .topLeading)
                        .onExitCommand { store.libraryPane = nil }
                    }
                }
                .overlay(alignment: .bottom) {
                    if narrow && store.libraryPane != nil { notices }
                }
            }
            .sheet(item: $store.ability, onDismiss: store.closeAbility) { ability in
                ShownRowsSheet(store: store, ability: ability)
            }
            .onChange(of: store.libraryPane) { _, pane in
                if pane == nil, store.librarySearch?.hasFocus != true { listFocused = true }
            }
            .confirmationDialog(PickerWords.text(.aiRemove), isPresented: Binding(
                get: { removal != nil }, set: { if !$0 { removal = nil } }
            ), titleVisibility: .visible, presenting: removal) { row in
                if let review = row.toReview {
                    Button(PickerWords.text(.aiRemove), role: .destructive) {
                        store.aiAdditions?.review(.remove(id: review.id))
                    }
                }
            } message: { row in
                Text([row.title, row.toReview?.detail ?? ""].joined(separator: "\n"))
            }
        } else if let message = store.libraryReadError ?? store.messages[.library] {
            ContentUnavailableView {
                Label(message, systemImage: "exclamationmark.triangle")
            } actions: {
                Button(homeWords.refresh, action: store.refresh)
            }
        } else {
            ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    private var notices: some View {
        VStack {
            if let action = store.quoteAction {
                Button(action.label, systemImage: "quote.opening") { store.openQuote?(action.id) }
                    .id(action.id)
                    .padding(DesignTokens.gapRelated)
                    .background(.regularMaterial, in: .capsule)
            }
            if store.libraryPane != .check, let review = store.inlineReview() {
                ReviewChangesView(store: store, review: review, words: homeWords)
                    .id(review.id).padding().background(.regularMaterial)
            } else {
                LibraryNoticeView(store: store, words: homeWords)
            }
        }
    }

    @ViewBuilder private func browser(_ library: HomeLibraryView) -> some View {
        let hasPending = store.libraryFilters.list == .addedByAi
            && store.aiAdditions?.state?.confirmations.isEmpty == false
        if store.libraryRows.isEmpty && !hasPending {
            let list = library.lists.first { $0.id == library.query.list }
            let searching = !library.query.query.isEmpty
            ContentUnavailableView {
                Label(list?.title ?? library.matches,
                      systemImage: searching ? "magnifyingglass" : list?.symbol ?? "books.vertical")
            } description: {
                if list != nil { Text(library.matches) }
            } actions: {
                if let list, list.count == 0 {
                    Button(homeWords.library, systemImage: "books.vertical") { store.visitLibrary(nil) }
                } else if store.libraryFilters != HomeStore.LibraryFilters() {
                    Button(library.words.clearFilters) {
                        if let list { store.show(list.id) }
                        else { store.clearFilters() }
                    }
                } else if library.canAdd {
                    Button(homeWords.addReference) { store.openAddReference() }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            ScrollViewReader { proxy in
                rows(library)
                    .onAppear {
                        if let selected = store.librarySelection { proxy.scrollTo(selected) }
                    }
                    .onChange(of: store.libraryLoading) { _, loading in
                        if !loading, store.libraryNotice?.change != nil,
                           let added = store.libraryRows.first(where: { store.chosen.contains($0.item) }) {
                            proxy.scrollTo(added.item)
                        }
                    }
            }
        }
    }

    private func rows(_ library: HomeLibraryView) -> some View {
        List(selection: Binding<Set<ItemRef>>(get: { store.chosen }, set: store.selectLibraryItems)) {
            if store.libraryFilters.list == .addedByAi, let additions = store.aiAdditions {
                PendingAdditions(additions: additions)
            }
            ForEach(store.libraryRows, id: \.item) { row in
                HStack(spacing: DesignTokens.gapGroup) {
                    Image(systemName: row.hasPdf ? "doc.richtext" : "text.document")
                        .font(.title2)
                        .foregroundStyle(row.hasPdf ? Color.accentColor : .secondary)
                        .frame(width: MacLayout.iconWidth)
                        .accessibilityHidden(!row.hasPdf)
                        .accessibilityLabel(library.words.pdf)
                    VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                        Text(row.title).macTextStyle(.headline).lineLimit(size > .large ? 3 : 2)
                            .help(row.title)
                        if !row.metadata.isEmpty {
                            Text(row.metadata).macTextStyle(.callout).foregroundStyle(.secondary)
                                .lineLimit(row.showKey ? nil : (size > .large ? 2 : 1)).help(row.metadata)
                        }
                        if let review = row.toReview {
                            Text(review.detail).foregroundStyle(.secondary).lineLimit(1)
                        }
                    }
                    Spacer()
                    if let review = row.toReview {
                        Button(PickerWords.text(.aiKeep)) { store.aiAdditions?.review(.keep(id: review.id)) }
                        Button(PickerWords.text(.aiRemove), role: .destructive) { removal = row }
                    }
                }
                .padding(.vertical, DesignTokens.gapRelated)
                .padding(.horizontal, DesignTokens.gapTight)
                .frame(minHeight: 56)
                .contentShape(Rectangle())
                .dropDestination(for: URL.self, isEnabled: row.canAttach) { urls, _ in
                    store.drop(urls, on: row)
                }
                .tag(row.item).id(row.item)
                .onAppear {
                    if row.item == store.libraryRows.last?.item { store.moreLibraryItems() }
                }
            }
        }
        .listStyle(.inset)
        .contentMargins(.bottom, noticeHeight, for: .scrollContent)
        .focused($listFocused)
        .onExitCommand {
            if store.libraryPane != nil { store.libraryPane = nil }
            else { store.selectLibraryItems([]) }
        }
        .onChange(of: store.showingSheet) { _, open in if !open { listFocused = true } }
        .contextMenu(forSelectionType: ItemRef.self) { items in
            HomeReferenceActions(store: store, library: library, items: items.sorted { $0.key < $1.key })
        } primaryAction: { items in
            if items.count == 1, let item = items.first { store.openReferencePane(item) }
        }
    }

    private func details(_ row: HomeLibraryRow, _ library: HomeLibraryView) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: DesignTokens.gapGroup) {
                Text(row.title).macTextStyle(.title2).fontWeight(.semibold)
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityAddTraits(.isHeader)
                let actions = HomeReferenceActions(store: store, library: library, items: [row.item], inspected: row)
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: DesignTokens.gapRelated) { actions }.fixedSize(horizontal: true, vertical: false)
                    VStack(alignment: .leading, spacing: DesignTokens.gapRelated) { actions }
                }
                .buttonStyle(.bordered)
                .disabled(store.busy || store.libraryLoading || store.libraryReadError != nil)
                Divider()
                VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                    ForEach(Array(row.details.enumerated()), id: \.offset) { index, property in
                        if index != 0 || property.label != library.words.title {
                            if index == 0 || row.details[index - 1].label != property.label {
                                Text(property.label).macTextStyle(.subheadline).foregroundStyle(.secondary)
                                    .accessibilityAddTraits(.isHeader)
                                    .padding(.top, index > 1 ? DesignTokens.gapRelated : 0)
                            }
                            if let link = property.link, let url = URL(string: link) {
                                Link(property.value, destination: url)
                            } else {
                                Text(property.value).textSelection(.enabled)
                            }
                        }
                    }
                }
                .macTextStyle(.body)
                .fixedSize(horizontal: false, vertical: true)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(DesignTokens.gapSection)
        }
        .background(.background.secondary)
    }
}

/// What can be done with the chosen references, the same in every menu.
private struct HomeReferenceActions: View {
    @ObservedObject var store: HomeStore
    let library: HomeLibraryView
    let items: [ItemRef]

    var inspected: HomeLibraryRow?
    var toolbar = false

    var body: some View {
        if !items.isEmpty {
            let row = inspected ?? (items.count == 1 ? store.libraryRows.first { $0.item == items[0] } : nil)
            if inspected != nil {
                Button(library.words.cite, systemImage: "document.on.document") { store.copy(items, app: store.listApp) }
                    .buttonStyle(.borderedProminent)
            } else {
                Button(library.words.cite) { store.copy(items, app: store.listApp) }
            }
            if let row, row.hasPdf {
                Button(PickerWords.text(.previewOpen)) { store.openPreview?(row.item) }
            } else if let row = inspected, row.canOpen {
                Button(store.model?.words.openReference ?? "") { store.openReference(row.item) }
            } else if let row = inspected, row.canAttach {
                Button(library.words.attachPdf) { store.attachPdf(to: row) }
            }
            if inspected != nil {
                Menu {
                    more(row)
                } label: {
                    Label(PickerWords.text(.actionsTitle), systemImage: "ellipsis.circle")
                }
                .labelStyle(.iconOnly)
                .menuStyle(.borderlessButton)
                .fixedSize()
                .help(PickerWords.text(.actionsTitle))
            } else {
                more(row)
            }
        }
    }

    @ViewBuilder private func more(_ row: HomeLibraryRow?) -> some View {
        if let row, let words = store.model?.words {
            if row.canOpen && (inspected == nil || row.hasPdf) { Button(words.openReference) { store.openReference(row.item) } }
            if row.canAttach && (inspected == nil || row.hasPdf || row.canOpen) { Button(library.words.attachPdf) { store.attachPdf(to: row) } }
        }
        ForEach(library.words.onReferences) { ability in
            Button(ability.title) { store.start(ability, on: items) }.disabled(store.busy)
        }
        if !toolbar, let model = store.model {
            Menu(model.words.exportReferences) {
                HomeExportOptions(choices: model.exports) { store.exportReferences(items, choice: $0) }
            }
        }
        if let edit = inspected?.edit { HomeActionButton(store: store, action: edit) }
    }
}

/// The toolbar's menu: the chosen references, then the library itself.
struct HomeLibraryActions: View {
    @ObservedObject var store: HomeStore
    let library: HomeLibraryView

    @Binding var choosingStyle: Bool

    var body: some View {
        let words = library.words
        if let keepAll = library.keepAll {
            Button(PickerWords.text(.aiKeepAll)) { store.aiAdditions?.review(keepAll) }
        }
        HomeReferenceActions(store: store, library: library, items: store.selectedItems, toolbar: true)
        Button(words.selectAll, action: store.selectAllLibraryItems).disabled(!library.canSelectAll)
        ForEach(words.abilities) { ability in
            Button(ability.title) { store.show(ability) }.disabled(store.busy)
        }
        if let undo = library.undo {
            Button(undo.label) { store.changeLibrary(.undo(change: undo.change)) }
        }
        if let model = store.model {
            Divider()
            HomeListActions(store: store, words: model.words, choosingStyle: $choosingStyle)
        }
        if let overview = store.overview {
            Divider()
            HomeActionList(store: store, actions: overview.actions)
            if store.reports[.library] != nil {
                Button(words.checkResults) { store.libraryPane = .check }
            }
            if !overview.actions.isEmpty { Text(overview.checked) }
        }
        Divider()
        if let model = store.model { Button(model.words.refresh, action: store.refresh) }
    }
}

extension AbilityOffer: Identifiable {}

/// What an ability shows, whichever it is.
private struct ShownRowsSheet: View {
    @ObservedObject var store: HomeStore
    let ability: AbilityOffer
    @State private var onlyNotes = false
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapGroup) {
            HStack {
                Text(ability.title).font(.headline)
                Spacer()
                Button(PickerWords.text(.done)) { dismiss() }.keyboardShortcut(.cancelAction)
            }
            if let shown = store.shownRows {
                let rows = shown.rows.filter { !onlyNotes || $0.note != nil }
                if let label = shown.onlyNotes { Toggle(label, isOn: $onlyNotes) }
                if let notice = shown.notice { Text(notice).foregroundStyle(.secondary) }
                if rows.isEmpty {
                    Text(shown.empty).frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    List(Array(rows.enumerated()), id: \.offset) { _, row in
                        VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
                            if let url = row.opens.flatMap(URL.init(string:)) {
                                Link(destination: url) { Text(row.heading) }
                            } else {
                                Text(row.heading)
                            }
                            if !row.text.isEmpty { Text(row.text).textSelection(.enabled) }
                            if let note = row.note {
                                Text(note).foregroundStyle(.secondary).textSelection(.enabled)
                            }
                        }
                        .padding(.vertical, DesignTokens.gapRelated)
                    }
                }
            } else if let failure = store.messages[.library] {
                Text(failure)
            } else {
                ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .padding()
        .frame(minWidth: 420, idealWidth: 560, minHeight: 320, idealHeight: 520)
        // Returning from the app a row opened can mean other rows.
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            store.show(ability)
        }
    }
}

/// What Check Library found, each with the one action that helps.
private struct HomeCheckResults: View {
    @ObservedObject var store: HomeStore
    let words: HomeWords

    var body: some View {
        Form {
            if let report = store.reports[.library] {
                Section {
                    Text(report.message).textSelection(.enabled)
                    if let note = report.note { Text(note).foregroundStyle(supportingInk) }
                    if let review = store.inlineReview() {
                        ReviewChangesView(store: store, review: review, words: words).id(review.id)
                    }
                }
                if !report.findings.isEmpty {
                    Section(words.needsAttention) {
                        ForEach(Array(report.findings.enumerated()), id: \.offset) { index, finding in
                            HomeFindingRow(store: store, index: index, finding: finding, words: words)
                        }
                    }
                }
            }
        }
        .formStyle(.grouped)
    }
}

struct LibraryFiltersMenu: View {
    @ObservedObject var store: HomeStore
    let library: HomeLibraryView

    var body: some View {
        let words = library.words
        Picker(words.show, selection: filter(\.list)) {
            Text(words.all).tag(nil as HomeLibraryListId?)
            ForEach(library.lists, id: \.id) { list in
                Text("\(list.title) (\(list.count))").tag(Optional(list.id))
            }
        }
        .pickerStyle(.inline)
        Divider()
        if library.sources.count > 1 {
            Picker(words.source, selection: filter(\.source)) {
                Text(words.all).tag(nil as String?)
                ForEach(library.sources, id: \.id) { Text($0.name).tag(Optional($0.id)) }
            }
        }
        Picker(words.year, selection: filter(\.year)) {
            Text(words.all).tag(nil as String?)
            ForEach(library.years, id: \.self) { Text($0).tag(Optional($0)) }
        }
        if library.knowsPdfs {
            Picker(words.files, selection: filter(\.pdf)) {
                Text(words.all).tag(nil as HomeLibraryPdf?)
                Text(words.withPdf).tag(Optional(HomeLibraryPdf.with))
                Text(words.withoutPdf).tag(Optional(HomeLibraryPdf.without))
            }
        }
        Picker(words.sort, selection: Binding<HomeLibrarySort>(
            get: { library.sort },
            set: { store.setLibraryFilter(\.sort, to: $0) }
        )) {
            ForEach(library.sorts, id: \.sort) { Text($0.title).tag($0.sort) }
        }
        Divider()
        Button(words.clearFilters, action: store.clearFilters)
            .disabled(store.libraryFilters == HomeStore.LibraryFilters())
    }

    private func filter<Value>(_ key: WritableKeyPath<HomeStore.LibraryFilters, Value>) -> Binding<Value> {
        Binding(get: { store.libraryFilters[keyPath: key] },
                set: { store.setLibraryFilter(key, to: $0) })
    }
}

private struct LibraryNoticeView: View {
    @ObservedObject var store: HomeStore
    let words: HomeWords
    @State private var hovering = false
    @FocusState private var focused: Bool

    var body: some View {
        Group {
            if store.busy && store.sharing == nil && !store.showingSheet {
                HStack {
                    ProgressView().controlSize(.small)
                    if let job = store.job {
                        Text(job.status)
                        if job.cancellable { Button(words.cancel, action: store.cancel) }
                    }
                }
            } else if let problem = store.libraryProblem {
                HStack {
                    Label(problem, systemImage: "exclamationmark.triangle").textSelection(.enabled)
                    Button(words.refresh, action: store.refresh)
                    close
                }
            } else if let notice = store.libraryNotice {
                HStack {
                    Text(notice.text).textSelection(.enabled)
                    if let path = notice.file {
                        Menu(URL(fileURLWithPath: path).lastPathComponent) {
                            Button(words.openDocument) { store.openDocument(path) }
                            Button(words.revealFile) { store.reveal(path) }
                        }.lineLimit(1).truncationMode(.middle).frame(maxWidth: 180)
                    }
                    if let undo = store.library?.undo, notice.change == undo.change {
                        Button(undo.label) { store.changeLibrary(.undo(change: undo.change)) }.focused($focused)
                    }
                    close
                }
                .onHover { hovering = $0 }
                .task(id: hovering || focused) {
                    guard !notice.problem, !hovering, !focused else { return }
                    try? await Task.sleep(for: .seconds(notice.change != nil ? 6 : 3))
                    if !Task.isCancelled, store.libraryNotice?.id == notice.id { store.libraryNotice = nil }
                }
                .id(notice.id)
            }
        }
        .padding(DesignTokens.gapRelated)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: DesignTokens.gapRelated))
        .padding(DesignTokens.gapRelated)
    }

    private var close: some View {
        Button(PickerWords.text(.dismissNotice), systemImage: "xmark", action: store.dismissLibraryNotice)
        .labelStyle(.iconOnly)
        .buttonStyle(.borderless)
    }
}

/// The engine supplies each request’s decisions and the values they affect.
private struct PendingAdditions: View {
    @ObservedObject var additions: AiAdditions

    var body: some View {
        ForEach(additions.state?.confirmations ?? [], id: \.id) { request in
            VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
                Text(request.title).macTextStyle(.headline)
                Text(request.explanation).fixedSize(horizontal: false, vertical: true)
                HStack {
                    ForEach(request.choices, id: \.label) { choice in
                        Button(choice.label) { additions.review(choice.decision) }
                    }
                }
                .buttonStyle(.bordered)
                .disabled(additions.busy)
            }
            .accessibilityElement(children: .contain)
            .padding(.vertical, DesignTokens.gapRelated)
        }
    }
}
