import SwiftUI

/// The Library: one list that fills the window. A reference's details, or what
/// Check Library found, stand beside it while they are wanted.
struct HomeLibraryBrowser: View {
    @ObservedObject var store: HomeStore
    let homeWords: HomeWords
    @State private var addingRecord = false
    @State private var removal: HomeLibraryRow?
    @FocusState private var searching: Bool

    var body: some View {
        if let library = store.library {
            GeometryReader { geometry in
                let wide = geometry.size.width >= 680
                VStack(spacing: 0) {
                    notices
                    HStack(spacing: 0) {
                        if wide || store.libraryPane == nil {
                            browser(library)
                        }
                        if store.libraryPane != nil {
                            if wide { Divider() }
                            pane(library, narrow: !wide)
                                .frame(width: wide ? max(290, geometry.size.width * 0.38) : nil)
                        }
                    }
                }
            }
            .sheet(isPresented: $addingRecord) {
                RecordFields(store: store, cancel: library.words.cancel)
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
            ReviewChangesView(store: store, review: review, words: ReviewChangesWords(homeWords))
                .id(review.id)
                .padding()
        }
    }

    private func browser(_ library: HomeLibraryView) -> some View {
        let words = library.words
        return VStack(spacing: DesignTokens.gapRelated) {
            TextField(words.search, text: filter(\.query))
                .textFieldStyle(.roundedBorder)
                .focused($searching)
                .background {
                    Button(words.search) { searching = true }
                        .keyboardShortcut("f", modifiers: .command)
                        .opacity(0)
                        .accessibilityHidden(true)
                }
                .padding([.top, .horizontal])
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
                additions(library)
            }
            .padding(.horizontal)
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
        .contextMenu(forSelectionType: ItemRef.self) { items in
            HomeReferenceActions(store: store, library: library, items: items.sorted { $0.key < $1.key })
        } primaryAction: { items in
            if items.count == 1, let item = items.first { store.openReferencePane(item) }
        }
    }

    private func additions(_ library: HomeLibraryView) -> some View {
        let words = library.words
        return Menu {
            Button(words.add) { addingRecord = true }
                .disabled(!library.canAdd)
            Button(homeWords.startReferences) { store.startReferences?(NSApp.keyWindow) }
            Button(homeWords.pasteToAdd) { store.openAddReference() }
                .disabled(!library.canAdd)
            Button(words.importFiles, action: store.chooseLibraryFiles)
                .disabled(!library.canAdd)
        } label: {
            Label(words.addMenu, systemImage: "plus")
        }
        .menuStyle(.borderlessButton)
        .fixedSize()
        .disabled(store.busy || store.libraryLoading || store.libraryReadError != nil)
    }

    private func filters(_ library: HomeLibraryView) -> some View {
        let words = library.words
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
            Label(words.filter, systemImage: "line.3.horizontal.decrease")
        }
        .menuStyle(.borderlessButton)
        .fixedSize()
    }

    private func filter<Value>(_ key: WritableKeyPath<HomeStore.LibraryFilters, Value>) -> Binding<Value> {
        Binding(get: { store.libraryFilters[keyPath: key] },
                set: { store.setLibraryFilter(key, to: $0) })
    }

    @ViewBuilder private func pane(_ library: HomeLibraryView, narrow: Bool) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                if narrow {
                    Button(library.words.back, systemImage: "chevron.left") { store.libraryPane = nil }
                } else {
                    Spacer()
                    Button(PickerWords.text(.closeWindow), systemImage: "xmark") { store.libraryPane = nil }
                        .labelStyle(.iconOnly)
                }
            }
            .buttonStyle(.borderless)
            .padding([.top, .horizontal])
            if store.libraryPane == .check {
                HomeCheckResults(store: store, words: homeWords)
            } else if let row = library.selected, row.item == store.librarySelection {
                details(row, library)
            } else {
                Spacer(minLength: 0)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func details(_ row: HomeLibraryRow, _ library: HomeLibraryView) -> some View {
        Form {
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
            Section {
                HomeReferenceActions(store: store, library: library, items: [row.item])
                // The reference is changed where it is kept.
                if let edit = row.edit { HomeActionButton(store: store, action: edit) }
            }
            .disabled(store.busy || store.libraryLoading || store.libraryReadError != nil)
        }
        .formStyle(.grouped)
    }
}

/// What can be done with the chosen references, the same in every menu.
private struct HomeReferenceActions: View {
    @ObservedObject var store: HomeStore
    let library: HomeLibraryView
    let items: [ItemRef]

    var body: some View {
        let words = library.words
        if !items.isEmpty {
            Button(words.cite) { store.copy(items, app: store.listApp) }
            if items.count == 1, let row = store.libraryRows.first(where: { $0.item == items[0] }) {
                if row.canOpen { Button(words.open) { store.openReference(row.item) } }
                if row.hasPdf { Button(PickerWords.text(.previewOpen)) { store.openPreview?(row.item) } }
                if row.canAttach { Button(words.attachPdf) { store.attachPdf(to: row) } }
            }
            Menu(words.export) {
                HomeExportOptions(choices: store.model?.exports ?? []) { store.exportReferences(items, choice: $0) }
            }
        }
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
                        ReviewChangesView(store: store, review: review, words: ReviewChangesWords(words)).id(review.id)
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
