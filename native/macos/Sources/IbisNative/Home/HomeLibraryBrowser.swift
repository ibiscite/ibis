import SwiftUI

/// The Library keeps its query and selection on the window store, including when
/// the inspector fills a narrow window or the person opens a manuscript.
struct HomeLibraryBrowser: View {
    @ObservedObject var store: HomeStore
    let homeWords: HomeWords
    @State private var addingRecord = false
    @State private var tools = false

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
                .sheet(isPresented: $addingRecord) {
                    RecordFields(store: store, cancel: library.words.cancel)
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
                    Button(words.add) { addingRecord = true }
                        .disabled(!library.canAdd)
                    if let home = store.model?.words {
                        Button(home.startReferences) { store.startReferences?(NSApp.keyWindow) }
                        Button(home.pasteToAdd) { store.openAddReference() }
                            .disabled(!library.canAdd)
                    }
                    Button(words.importFiles, action: store.chooseLibraryFiles)
                        .disabled(!library.canAdd)
                } label: {
                    Label(words.addMenu, systemImage: "plus")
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
                    get: { store.chosen }, set: store.selectLibraryItems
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
        let ids = store.selectedItems
        Button(words.selectAll, action: store.selectAllLibraryItems)
            .disabled(!library.canSelectAll)
        if let undo = library.undo { Button(undo.label) { store.changeLibrary(.undo(change: undo.change)) } }
        if !ids.isEmpty {
            Button(words.cancel) { store.selectLibraryItems([]) }
            Button(words.cite) { store.copy(ids, app: nil) }
            if ids.count == 1, store.libraryRows.contains(where: { $0.item == ids[0] && $0.canOpen }) {
                Button(words.open) { store.openReference(ids[0]) }
            }
            Menu(words.export) {
                HomeExportOptions(choices: store.model?.exports ?? []) { store.exportReferences(ids, choice: $0) }
            }
        }
    }

    private func filters(_ library: HomeLibraryView) -> some View {
        let words = library.words
        return Menu {
            Picker(words.source, selection: filter(\.source)) {
                Text(words.all).tag(nil as String?)
                ForEach(library.sources, id: \.id) { Text($0.name).tag(Optional($0.id)) }
            }
            Picker(words.year, selection: filter(\.year)) {
                Text(words.all).tag(nil as String?)
                ForEach(library.years, id: \.self) { Text($0).tag(Optional($0)) }
            }
            Picker(words.sort, selection: Binding<HomeLibrarySort?>(
                get: { library.sort },
                set: { store.setLibraryFilter(\.sort, to: $0) }
            )) {
                Text(words.dateAdded).tag(Optional(HomeLibrarySort.dateAdded))
                Text(words.title).tag(Optional(HomeLibrarySort.title))
                Text(words.author).tag(Optional(HomeLibrarySort.author))
                Text(words.year).tag(Optional(HomeLibrarySort.year))
                Text(words.relevance).tag(Optional(HomeLibrarySort.relevance))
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
                        if store.chosen.isEmpty {
                            Button(words.cite) { store.copy([row.item], app: nil) }
                            if row.canOpen { Button(words.open) { store.openReference(row.item) } }
                        }
                        // The reference is changed where it is kept.
                        if let edit = row.edit { HomeActionButton(store: store, action: edit) }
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
}
