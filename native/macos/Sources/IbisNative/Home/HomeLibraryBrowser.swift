import SwiftUI

/// The Library keeps its query and selection on the window store, including when
/// the inspector fills a narrow window or the person opens a manuscript.
struct HomeLibraryBrowser: View {
    @ObservedObject var store: HomeStore
    let homeWords: HomeWords
    @State private var editor: Editor?
    @State private var tools = false
    @State private var purge: [HomeLibraryItem] = []
    @State private var publication = ""
    @State private var before = ""
    @State private var preview: [HomeLibraryItem] = []

    private enum Editor: Identifiable {
        case reference(HomeLibraryRow?)
        case collection
        case rename(HomeLibraryChoice)
        case venue
        case savedSearch(HomeLibraryQuery)

        var id: String {
            switch self {
            case .reference: "reference"
            case .collection: "collection"
            case .rename: "rename"
            case .venue: "venue"
            case .savedSearch: "savedSearch"
            }
        }
    }

    var body: some View {
        Group {
            if let library = store.library {
                GeometryReader { geometry in
                    let wide = geometry.size.width >= 680
                    VStack(spacing: 0) {
                        if store.busy || store.messages[.library] != nil || store.receipt != nil {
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
                        if let review = store.inlineReview() {
                            ReviewChangesView(store: store, review: review, words: ReviewChangesWords(homeWords))
                                .id(review.id)
                        }
                        if wide {
                            HSplitView {
                                browser(library).frame(minWidth: 300)
                                detail(library, narrow: false).frame(minWidth: 290)
                            }
                        } else {
                            let opened = store.showingLibraryDetail && library.selected?.item == store.librarySelection && library.selected != nil
                            ZStack {
                                browser(library).opacity(opened ? 0 : 1).allowsHitTesting(!opened).accessibilityHidden(opened)
                                if opened { detail(library, narrow: true) }
                            }
                        }
                    }
                }
                .toolbar {
                    ToolbarItem {
                        Button(homeWords.library, systemImage: "info.circle") { tools.toggle() }
                            .popover(isPresented: $tools) {
                                HomeLibraryTools(store: store, words: homeWords).frame(width: 440, height: 420)
                            }
                    }
                    ToolbarItem {
                        Menu { actions(library) } label: {
                            Label("\(store.chosen.count)", systemImage: "ellipsis.circle")
                        }
                        .disabled(store.busy || store.libraryLoading)
                    }
                }
                .confirmationDialog(library.words.confirmDelete, isPresented: Binding(
                    get: { !purge.isEmpty }, set: { if !$0 { purge = [] } }
                ), titleVisibility: .visible, presenting: purge) { items in
                    Button(library.words.deletePermanently, role: .destructive) {
                        store.changeLibrary(.deletePermanently(confirmed: true, items: items))
                    }
                }
                .confirmationDialog("\(before)\n\(library.words.venue) (\(preview.count)) → \(publication)", isPresented: Binding(
                    get: { !preview.isEmpty }, set: { if !$0 { preview = [] } }
                ), titleVisibility: .visible, presenting: preview) { items in
                    Button(library.words.applyVenue) { store.changeLibrary(.setVenue(items: items, venue: publication)) }
                }
                .sheet(item: $editor) {
                    editorSheet($0, words: library.words)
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
    }

    private func browser(_ library: HomeLibraryView) -> some View {
        let words = library.words
        return VStack(spacing: 0) {
            TextField(words.search, text: filter(\.query))
                .textFieldStyle(.roundedBorder)
                .padding([.top, .horizontal])
            HStack {
                filters(library)
                Spacer()
                Menu {
                    Button(words.add) { editor = .reference(nil) }
                        .disabled(library.query.trash)
                    Button(words.importFiles, action: store.chooseLibraryFiles)
                        .disabled(library.query.trash)
                    Divider()
                    Button(words.newCollection) { editor = .collection }
                    Button(words.saveSearch) { editor = .savedSearch(store.displayedLibraryFilters.request()) }
                } label: {
                    Label(words.add, systemImage: "plus")
                }
                .menuStyle(.borderlessButton)
                .fixedSize()
                .disabled(store.busy || store.libraryLoading || store.libraryReadError != nil)
            }
            .padding(.horizontal)
            if store.libraryRows.isEmpty {
                ContentUnavailableView {
                    Label(library.matches, systemImage: "books.vertical")
                } actions: {
                    Button(words.clearFilters, action: store.clearFilters)
                }
            } else {
                List(selection: Binding<Set<ItemRef>>(
                    get: { Set(store.chosen.keys) }, set: store.selectLibraryItems
                )) {
                    ForEach(store.libraryRows, id: \.item) { row in
                        let sources = library.sources.filter { row.sources.contains($0.id) }.map(\.name)
                        HStack {
                            VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                                Text(row.title).font(.headline).lineLimit(2)
                                Text(([row.author, row.year, row.key] + sources).filter { !$0.isEmpty }.joined(separator: " · "))
                                    .foregroundStyle(.secondary).lineLimit(1)
                            }
                            Spacer()
                            if row.hasPdf { Image(systemName: "doc").accessibilityLabel(words.pdf) }
                        }
                        .padding(.vertical, DesignTokens.gapTight)
                        .tag(row.item)
                        .onAppear {
                            if row.item == store.libraryRows.last?.item { store.moreLibraryItems() }
                        }
                        .onTapGesture(count: 2) {
                            store.selectLibraryItems([row.item])
                            store.showingLibraryDetail = true
                        }
                    }
                }
            }
        }
    }

    @ViewBuilder private func actions(_ library: HomeLibraryView) -> some View {
        let words = library.words
        let items = store.selectedItems
        let ids = items.map(\.item)
        Button(words.selectAll, action: store.selectAllLibraryItems)
            .disabled(library.total == 0 || library.total > library.selectionLimit)
        if library.canUndo { Button(words.undo) { store.changeLibrary(.undo) } }
        if let group = library.collections.first(where: { $0.id == library.query.collection }),
           let revision = group.revision {
            Button(words.renameCollection) { editor = .rename(group) }
            Button(words.deleteCollection) { store.changeLibrary(.deleteCollection(collection: group.id, revision: revision)) }
        }
        if !items.isEmpty {
            Button(words.cancel) { store.selectLibraryItems([]) }
            if library.query.trash {
                Button(words.restore) { store.changeLibrary(.restore(items: items)) }
                Button(words.deletePermanently, role: .destructive) { purge = items }
            } else {
                Button(words.cite) { store.copy(ids, app: nil) }
                if ids.count == 1 { Button(words.open) { store.openReference(ids[0]) } }
                Menu(words.export) {
                    HomeExportOptions(choices: store.model?.exports ?? []) { store.exportReferences(ids, choice: $0) }
                }
                if !library.collections.isEmpty {
                    Menu(words.addToCollection) {
                        ForEach(library.collections, id: \.id) { c in
                            Button(c.title) { store.changeLibrary(.addToCollection(collection: c.id, items: items)) }
                        }
                    }
                    Menu(words.removeFromCollection) {
                        ForEach(library.collections, id: \.id) { c in
                            Button(c.title) { store.changeLibrary(.removeFromCollection(collection: c.id, items: items)) }
                        }
                    }
                }
                Button(words.applyVenue) { editor = .venue }
                if items.count == 2 {
                    Menu(words.merge) {
                        Text(words.keep)
                        ForEach(0..<2, id: \.self) { i in
                            Button(store.libraryRows.first(where: { $0.item == ids[i] })?.title ?? ids[i].key) {
                                store.changeLibrary(.merge(keep: items[i], retire: items[1-i]))
                            }
                        }
                    }
                }
                Button(words.moveToTrash, role: .destructive) { store.changeLibrary(.trash(items: items)) }
            }
        }
    }

    private func filters(_ library: HomeLibraryView) -> some View {
        let words = library.words
        return Menu {
            Toggle(words.trash, isOn: filter(\.trash))
            Picker(words.source, selection: filter(\.source)) {
                Text(words.all).tag(nil as String?)
                ForEach(library.sources, id: \.id) { Text($0.name).tag(Optional($0.id)) }
            }
            Picker(words.year, selection: filter(\.year)) {
                Text(words.all).tag(nil as String?)
                ForEach(library.years, id: \.self) { Text($0).tag(Optional($0)) }
            }
            Picker(words.collections, selection: filter(\.collection)) {
                Text(words.all).tag(nil as String?)
                ForEach(library.collections, id: \.id) { Text($0.title).tag(Optional($0.id)) }
            }
            Picker(words.savedSearches, selection: Binding(get: { store.librarySavedSearch }, set: store.selectLibrarySearch)) {
                Text(words.all).tag(nil as String?)
                ForEach(library.savedSearches, id: \.id) { Text($0.title).tag(Optional($0.id)) }
            }
            Picker(words.sort, selection: Binding<HomeLibrarySort?>(
                get: { library.query.sort ?? (library.query.query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                    ? .dateAdded : .relevance) },
                set: { store.setLibraryFilter(\.sort, to: $0) }
            )) {
                Text(words.dateAdded).tag(Optional(HomeLibrarySort.dateAdded))
                Text(words.title).tag(Optional(HomeLibrarySort.title))
                Text(words.author).tag(Optional(HomeLibrarySort.author))
                Text(words.year).tag(Optional(HomeLibrarySort.year))
                Text(words.relevance).tag(Optional(HomeLibrarySort.relevance))
            }
            Picker(words.files, selection: filter(\.pdf)) {
                Text(words.all).tag(nil as HomeLibraryPdf?)
                Text(words.withPdf).tag(Optional(HomeLibraryPdf.with))
                Text(words.withoutPdf).tag(Optional(HomeLibraryPdf.without))
            }
        } label: {
            let saved = library.savedSearches.first { $0.id == library.query.savedSearch }?.title
            let collection = library.collections.first { $0.id == library.query.collection }?.title
            Label(saved ?? (library.query.trash ? words.trash : collection ?? words.all),
                  systemImage: "line.3.horizontal.decrease")
        }
        .menuStyle(.borderlessButton)
        .fixedSize()
    }

    private func filter<Value>(_ key: WritableKeyPath<HomeStore.LibraryFilters, Value>) -> Binding<Value> {
        Binding(get: { store.displayedLibraryFilters[keyPath: key] },
                set: { store.setLibraryFilter(key, to: $0) })
    }

    @ViewBuilder private func detail(_ library: HomeLibraryView, narrow: Bool) -> some View {
        let words = library.words
        if let row = library.selected, row.item == store.librarySelection {
            VStack(alignment: .leading, spacing: 0) {
                if narrow {
                    Button(words.back, systemImage: "chevron.left") { store.showingLibraryDetail = false }
                        .buttonStyle(.borderless)
                        .padding()
                }
                Form {
                    Section {
                        Text(row.title).font(.title2)
                        if !row.author.isEmpty { LabeledContent(words.author, value: row.author) }
                        if !row.year.isEmpty { LabeledContent(words.year, value: row.year) }
                        LabeledContent(words.key, value: row.key)
                        if !row.venue.isEmpty { LabeledContent(words.venue, value: row.venue) }
                        if row.hasPdf { Label(words.pdf, systemImage: "doc") }
                    }
                    if !row.notes.isEmpty {
                        Section(words.notes) {
                            Text(row.notes).textSelection(.enabled)
                        }
                    }
                    Section {
                        if !library.query.trash {
                            if store.chosen.isEmpty { Button(words.open) { store.openReference(row.item) } }
                            Button(words.edit) { editor = .reference(row) }
                        }
                        actions(library)
                    }
                    .disabled(store.busy || store.libraryLoading || store.libraryReadError != nil)
                }
                .formStyle(.grouped)
            }
        } else {
            Spacer(minLength: 0)
        }
    }

    @ViewBuilder private func editorSheet(_ editor: Editor, words: HomeLibraryWords) -> some View {
        switch editor {
        case let .reference(row):
            HomeLibraryEditor(words: words, row: row) { title, author, year, notes, key, venue in
                if let row {
                    store.changeLibrary(.edit(author: author, item: row.item, key: key, notes: notes,
                                              revision: row.revision, title: title, venue: venue, year: year))
                } else {
                    store.changeLibrary(.add(author: author, key: key, notes: notes, title: title, venue: venue, year: year))
                }
            }
        case .collection:
            HomeLibraryName(title: words.newCollection, words: words) {
                store.changeLibrary(.createCollection(name: $0))
            }
        case let .rename(group):
            HomeLibraryName(title: words.renameCollection, words: words) { name in
                if let revision = group.revision {
                    store.changeLibrary(.renameCollection(collection: group.id, name: name, revision: revision))
                }
            }
        case .venue:
            HomeLibraryName(title: words.venue, words: words, preview: true) { venue in
                publication = venue
                before = store.libraryRows.filter { store.chosen[$0.item] != nil }.prefix(5)
                    .map { "\($0.title) · \($0.venue)" }.joined(separator: "\n")
                preview = store.selectedItems
            }
        case let .savedSearch(query):
            HomeLibraryName(title: words.saveSearch, words: words) {
                store.changeLibrary(.saveSearch(name: $0, query: query))
            }
        }
    }
}

private struct HomeLibraryEditor: View {
    @Environment(\.dismiss) private var dismiss
    let words: HomeLibraryWords
    let row: HomeLibraryRow?
    let save: (String, String, String, String, String, String) -> Void
    @State private var title: String
    @State private var author: String
    @State private var year: String
    @State private var key: String
    @State private var venue: String
    @State private var notes: String

    init(words: HomeLibraryWords, row: HomeLibraryRow?, save: @escaping (String, String, String, String, String, String) -> Void) {
        self.words = words
        self.row = row
        self.save = save
        _title = State(initialValue: row?.title ?? "")
        _author = State(initialValue: row?.author ?? "")
        _year = State(initialValue: row?.year ?? "")
        _key = State(initialValue: row?.key ?? "")
        _venue = State(initialValue: row?.venue ?? "")
        _notes = State(initialValue: row?.notes ?? "")
    }

    var body: some View {
        VStack(alignment: .leading) {
            Text(row == nil ? words.add : words.edit).font(.headline)
            Form {
                TextField(words.title, text: $title)
                TextField(words.author, text: $author)
                TextField(words.year, text: $year)
                TextField(words.key, text: $key)
                TextField(words.venue, text: $venue)
                LabeledContent(words.notes) {
                    TextEditor(text: $notes)
                        .frame(minHeight: 120)
                        .accessibilityLabel(words.notes)
                }
            }
            HStack {
                Spacer()
                Button(words.cancel) { dismiss() }.keyboardShortcut(.cancelAction)
                Button(words.save) {
                    save(title, author, year, notes, key, venue)
                    dismiss()
                }
                .keyboardShortcut(.defaultAction)
                .disabled(title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
        .padding()
        .frame(minWidth: 420)
    }
}

private struct HomeLibraryName: View {
    @Environment(\.dismiss) private var dismiss
    let title: String
    let words: HomeLibraryWords
    var preview = false
    let save: (String) -> Void
    @State private var name = ""

    var body: some View {
        VStack(alignment: .leading) {
            Text(title).font(.headline)
            TextField(words.name, text: $name)
            HStack {
                Spacer()
                Button(words.cancel) { dismiss() }.keyboardShortcut(.cancelAction)
                Button(preview ? words.preview : words.save) {
                    save(name)
                    dismiss()
                }
                .keyboardShortcut(.defaultAction)
                .disabled(!preview && name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
        .padding()
        .frame(minWidth: 340)
    }
}
