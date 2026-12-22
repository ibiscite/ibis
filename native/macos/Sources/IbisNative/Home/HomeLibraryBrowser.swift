import SwiftUI

/// The Library keeps its query and selection on the window store, including when
/// the inspector fills a narrow window or the person opens a manuscript.
struct HomeLibraryBrowser: View {
    @ObservedObject var store: HomeStore
    let homeWords: HomeWords
    @State private var editor: Editor?

    private enum Editor: Identifiable {
        case reference(HomeLibraryRow?)
        case collection
        case savedSearch(HomeLibraryQuery)

        var id: String {
            switch self {
            case .reference: "reference"
            case .collection: "collection"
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
                        } else if store.showingLibraryDetail, let row = library.selected,
                                  row.item == store.librarySelection {
                            detail(library, narrow: true)
                        } else {
                            browser(library)
                        }
                    }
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
            if library.rows.isEmpty {
                ContentUnavailableView(words.empty, systemImage: "books.vertical")
            } else {
                ScrollViewReader { scroll in
                    List(selection: Binding(
                        get: { store.librarySelection },
                        set: { selection in
                            guard let selection else { return }
                            store.selectLibraryItem(selection)
                        }
                    )) {
                        ForEach(library.rows, id: \.item) { row in
                            HStack {
                                VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                                    Text(row.title).font(.headline).lineLimit(2)
                                    if !row.author.isEmpty || !row.year.isEmpty {
                                        Text([row.author, row.year].filter { !$0.isEmpty }.joined(separator: " · "))
                                            .foregroundStyle(.secondary)
                                            .lineLimit(1)
                                    }
                                }
                                Spacer()
                                if row.hasPdf {
                                    Image(systemName: "doc").accessibilityLabel(words.pdf)
                                }
                            }
                            .padding(.vertical, DesignTokens.gapTight)
                            .contentShape(Rectangle())
                            .tag(row.item)
                            .id(row.item)
                            .onTapGesture {
                                store.selectLibraryItem(row.item)
                            }
                        }
                    }
                    .onAppear {
                        if let selection = store.librarySelection { scroll.scrollTo(selection) }
                    }
                }
            }
        }
    }

    private func filters(_ library: HomeLibraryView) -> some View {
        let words = library.words
        return Menu {
            Toggle(words.trash, isOn: filter(\.trash))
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
            Picker(words.pdf, selection: filter(\.pdf)) {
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
                        if row.hasPdf { Label(words.pdf, systemImage: "doc") }
                    }
                    if !row.notes.isEmpty {
                        Section(words.notes) {
                            Text(row.notes).textSelection(.enabled)
                        }
                    }
                    Section {
                        if library.query.trash {
                            Button(words.restore) { store.changeLibrary(.restore(item: row.item, revision: row.revision)) }
                        } else {
                            Button(words.cite) { store.copy([row.item], app: nil) }
                            if row.hasPdf {
                                Button(words.pdf) { store.openReference(row.item) }
                            }
                            Button(words.edit) { editor = .reference(row) }
                            if !library.collections.isEmpty {
                                Menu(words.addToCollection) {
                                    ForEach(library.collections, id: \.id) { collection in
                                        Button(collection.title) {
                                            store.changeLibrary(.addToCollection(collection: collection.id,
                                                                                 item: row.item, revision: row.revision))
                                        }
                                        .disabled(row.collections.contains(collection.id))
                                    }
                                }
                            }
                            Button(words.moveToTrash, role: .destructive) {
                                store.changeLibrary(.trash(item: row.item, revision: row.revision))
                            }
                        }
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
            HomeLibraryEditor(words: words, row: row) { title, author, year, notes in
                if let row {
                    store.changeLibrary(.edit(author: author, item: row.item, notes: notes,
                                              revision: row.revision, title: title, year: year))
                } else {
                    store.changeLibrary(.add(author: author, notes: notes, title: title, year: year))
                }
            }
        case .collection:
            HomeLibraryName(title: words.newCollection, words: words) {
                store.changeLibrary(.createCollection(name: $0))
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
    let save: (String, String, String, String) -> Void
    @State private var title: String
    @State private var author: String
    @State private var year: String
    @State private var notes: String

    init(words: HomeLibraryWords, row: HomeLibraryRow?, save: @escaping (String, String, String, String) -> Void) {
        self.words = words
        self.row = row
        self.save = save
        _title = State(initialValue: row?.title ?? "")
        _author = State(initialValue: row?.author ?? "")
        _year = State(initialValue: row?.year ?? "")
        _notes = State(initialValue: row?.notes ?? "")
    }

    var body: some View {
        VStack(alignment: .leading) {
            Text(row == nil ? words.add : words.edit).font(.headline)
            Form {
                TextField(words.title, text: $title)
                TextField(words.author, text: $author)
                TextField(words.year, text: $year)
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
                    save(title, author, year, notes)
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
    let save: (String) -> Void
    @State private var name = ""

    var body: some View {
        VStack(alignment: .leading) {
            Text(title).font(.headline)
            TextField(words.name, text: $name)
            HStack {
                Spacer()
                Button(words.cancel) { dismiss() }.keyboardShortcut(.cancelAction)
                Button(words.save) {
                    save(name)
                    dismiss()
                }
                .keyboardShortcut(.defaultAction)
                .disabled(name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
        .padding()
        .frame(minWidth: 340)
    }
}
