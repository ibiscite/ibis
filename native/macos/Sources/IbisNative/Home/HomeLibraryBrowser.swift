import SwiftUI

/// The Library: one list that fills the window. A reference's details, or what
/// Check Library found, stand beside it while they are wanted.
struct HomeLibraryBrowser: View {
    @ObservedObject var store: HomeStore
    let homeWords: HomeWords
    @State private var removal: HomeLibraryRow?
    @FocusState private var listFocused: Bool

    var body: some View {
        if let library = store.library {
            VStack(spacing: 0) {
                notices
                browser(library)
            }
            // The window decides the height. A message that is still measuring itself can ask for more than the
            // window has, and then the list stays pushed out of it.
            .frame(minHeight: 0, maxHeight: .infinity, alignment: .top)
            .inspector(isPresented: Binding(
                get: { store.libraryPane != nil },
                set: { if !$0 { store.libraryPane = nil } }
            )) {
                Group {
                    if store.libraryPane == .check {
                        HomeCheckResults(store: store, words: homeWords)
                    } else if let row = library.selected, row.item == store.librarySelection || store.libraryLoading {
                        // The last reference's details stay until the next one's are here; their actions wait.
                        details(row, library).id(row.item)
                    } else if store.libraryLoading {
                        ProgressView()
                    }
                }
                .inspectorColumnWidth(min: MacLayout.homeDetailsMinimum, ideal: 330)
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

    @ViewBuilder private var notices: some View {
        if store.busy || store.messages[.library] != nil || store.receipt != nil || store.savedFiles[.library] != nil {
            Form {
                HomeStatusRows(store: store, words: homeWords)
            }
            .formStyle(.grouped)
            .fixedSize(horizontal: false, vertical: true)
        }
        if let error = store.libraryReadError {
            Label(error, systemImage: "exclamationmark.triangle")
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding()
        }
        // Check Library shows its own changes beside what it found.
        if store.libraryPane != .check, let review = store.inlineReview() {
            ReviewChangesView(store: store, review: review, words: homeWords)
                .id(review.id)
                .padding()
        }
    }

    private func browser(_ library: HomeLibraryView) -> some View {
        let words = library.words
        return VStack(spacing: DesignTokens.gapRelated) {
            HStack {
                Picker(words.show, selection: filter(\.list)) {
                    Text(words.all).tag(nil as HomeLibraryListId?)
                    ForEach(library.lists, id: \.id) { list in
                        Text("\(list.title) (\(list.count))").tag(Optional(list.id))
                    }
                }
                .pickerStyle(.menu)
                .fixedSize()
                filters(library)
                Spacer()
                if let keepAll = library.keepAll {
                    Button(PickerWords.text(.aiKeepAll)) { store.aiAdditions?.review(keepAll) }
                }
            }
            .padding([.top, .horizontal])
            if let note = library.note {
                Text(note).foregroundStyle(supportingInk)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal)
            }
            if store.libraryRows.isEmpty {
                ContentUnavailableView {
                    Label(library.matches, systemImage: "books.vertical")
                } actions: {
                    if store.libraryFilters != HomeStore.LibraryFilters() {
                        Button(words.clearFilters, action: store.clearFilters)
                    }
                }
                .frame(maxHeight: .infinity)
            } else {
                rows(library)
            }
        }
    }

    private func rows(_ library: HomeLibraryView) -> some View {
        List(selection: Binding<Set<ItemRef>>(get: { store.chosen }, set: store.selectLibraryItems)) {
            ForEach(store.libraryRows, id: \.item) { row in
                let sources = library.sources.count > 1
                    ? library.sources.filter { row.sources.contains($0.id) }.map(\.name) : []
                HStack {
                    VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                        Text(row.title).font(.headline).lineLimit(2)
                        Text(([row.author, row.year, row.key] + sources).filter { !$0.isEmpty }.joined(separator: " · "))
                            .foregroundStyle(.secondary).lineLimit(1)
                        if let review = row.toReview {
                            Text(review.detail).foregroundStyle(.secondary).lineLimit(1)
                        }
                    }
                    Spacer()
                    if let review = row.toReview {
                        Button(PickerWords.text(.aiKeep)) { store.aiAdditions?.review(.keep(id: review.id)) }
                        Button(PickerWords.text(.aiRemove), role: .destructive) { removal = row }
                    }
                    if row.hasPdf { Image(systemName: "doc").accessibilityLabel(library.words.pdf) }
                }
                .padding(.vertical, DesignTokens.gapTight)
                .tag(row.item)
                .onAppear {
                    if row.item == store.libraryRows.last?.item { store.moreLibraryItems() }
                }
            }
        }
        .focused($listFocused)
        .contextMenu(forSelectionType: ItemRef.self) { items in
            HomeReferenceActions(store: store, library: library, items: items.sorted { $0.key < $1.key })
        } primaryAction: { items in
            if items.count == 1, let item = items.first { store.openReferencePane(item) }
        }
    }

    private func filters(_ library: HomeLibraryView) -> some View {
        let words = library.words
        let filters = store.libraryFilters
        let names = [
            library.sources.first { $0.id == filters.source }?.name,
            filters.year,
            filters.pdf.map { $0 == .with ? words.withPdf : words.withoutPdf },
            library.sorts.first { $0.sort == filters.sort }?.title
        ].compactMap { $0 }
        let active = names.joined(separator: " · ")
        return Menu {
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
            Picker(words.sort, selection: Binding<HomeLibrarySort>(
                get: { library.sort },
                set: { store.setLibraryFilter(\.sort, to: $0) }
            )) {
                ForEach(library.sorts, id: \.sort) { Text($0.title).tag($0.sort) }
            }
            if library.knowsPdfs {
                Picker(words.files, selection: filter(\.pdf)) {
                    Text(words.all).tag(nil as HomeLibraryPdf?)
                    Text(words.withPdf).tag(Optional(HomeLibraryPdf.with))
                    Text(words.withoutPdf).tag(Optional(HomeLibraryPdf.without))
                }
            }
        } label: {
            Label {
                Text(names.isEmpty ? words.filter : active)
            } icon: {
                // The menu button takes its spoken name from the picture, whatever the text beside it says.
                Image(nsImage: NSImage(systemSymbolName: "line.3.horizontal.decrease",
                                       accessibilityDescription: words.filter) ?? NSImage())
            }
        }
        .menuStyle(.borderlessButton)
        .accessibilityLabel(words.filter)
        .accessibilityValue(active)
        .help(words.filter)
    }

    private func filter<Value>(_ key: WritableKeyPath<HomeStore.LibraryFilters, Value>) -> Binding<Value> {
        Binding(get: { store.libraryFilters[keyPath: key] },
                set: { store.setLibraryFilter(key, to: $0) })
    }

    private func details(_ row: HomeLibraryRow, _ library: HomeLibraryView) -> some View {
        Form {
            Section {
                VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                    Text(row.title).font(.title3)
                    Text([row.author, row.year].filter { !$0.isEmpty }.joined(separator: " · "))
                        .foregroundStyle(.secondary)
                }
                .textSelection(.enabled)
                .fixedSize(horizontal: false, vertical: true)
                let actions = HomeReferenceActions(store: store, library: library, items: [row.item], inspected: row)
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: DesignTokens.gapTight) { actions }
                    VStack(alignment: .leading) { actions }
                }
                .buttonStyle(.bordered)
                .disabled(store.busy || store.libraryLoading || store.libraryReadError != nil)
            }
            Section {
                ForEach(Array(row.details.enumerated()), id: \.offset) { _, property in
                    LabeledContent(property.label) {
                        if let link = property.link, let url = URL(string: link) {
                            Link(property.value, destination: url)
                        } else {
                            Text(property.value).textSelection(.enabled)
                        }
                    }
                }
            }
        }
        .formStyle(.grouped)
    }
}

/// What can be done with the chosen references, the same in every menu.
private struct HomeReferenceActions: View {
    @ObservedObject var store: HomeStore
    let library: HomeLibraryView
    let items: [ItemRef]

    var inspected: HomeLibraryRow?

    var body: some View {
        if !items.isEmpty {
            let row = inspected ?? (items.count == 1 ? store.libraryRows.first { $0.item == items[0] } : nil)
            Button(library.words.cite) { store.copy(items, app: store.listApp) }
            if let row, row.hasPdf {
                Button(PickerWords.text(.previewOpen)) { store.openPreview?(row.item) }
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
        let words = library.words
        if let row {
            if row.canOpen { Button(words.open) { store.openReference(row.item) } }
            if row.canAttach { Button(words.attachPdf) { store.attachPdf(to: row) } }
        }
        Menu(words.export) {
            HomeExportOptions(choices: store.model?.exports ?? []) { store.exportReferences(items, choice: $0) }
        }
        if let edit = inspected?.edit { HomeActionButton(store: store, action: edit) }
    }
}

/// The toolbar's menu: the chosen references, then the library itself.
struct HomeLibraryActions: View {
    @ObservedObject var store: HomeStore
    let library: HomeLibraryView

    var body: some View {
        let words = library.words
        HomeReferenceActions(store: store, library: library, items: store.selectedItems)
        Divider()
        Button(words.selectAll, action: store.selectAllLibraryItems)
            .disabled(!library.canSelectAll)
        if let undo = library.undo { Button(undo.label) { store.changeLibrary(.undo(change: undo.change)) } }
        if let overview = store.overview {
            Divider()
            HomeActionList(store: store, actions: overview.actions)
            if store.reports[.library] != nil {
                Button(words.checkResults) { store.libraryPane = .check }
            }
            if !overview.actions.isEmpty { Text(overview.checked) }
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
