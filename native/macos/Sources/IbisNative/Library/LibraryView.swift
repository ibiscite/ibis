import SwiftUI

/// The host supplies the selected reference and a qualified PDF opener when
/// one is available. The Library does not resolve opaque attachment IDs.
@MainActor
struct LibraryView: View {
    let source: LibrarySource
    let engine: LibraryEngine
    var openPDF: ((LibraryPDFPage) async throws -> Void)?

    var body: some View {
        LibrarySearchView(source: source, engine: engine, openPDF: openPDF)
            .id(source)
    }
}

@MainActor
private struct LibrarySearchView: View {
    let source: LibrarySource
    let engine: LibraryEngine
    let openPDF: ((LibraryPDFPage) async throws -> Void)?

    @State private var attachments: [LibraryAttachment]?
    @State private var attachment: String?
    @State private var query = ""
    @State private var search: LibraryPassageSearch?
    @State private var searchAttempt = 0
    @State private var results: LibraryPassages?
    @State private var selection: Int?
    @State private var action: Action?
    @State private var citation: String?
    @State private var problem: String?

    private enum Action: Equatable {
        case open, cite
    }

    var body: some View {
        NavigationSplitView {
            List(attachments ?? [], selection: $attachment) { file in
                Label(file.title ?? String(localized: "PDF"), systemImage: "doc")
                    .tag(file.id)
            }
            .navigationTitle("Library")
            .overlay {
                if let attachments, attachments.isEmpty {
                    ContentUnavailableView("No Searchable PDFs", systemImage: "doc")
                }
            }
        } content: {
            Group {
                if let results, !results.matches.isEmpty {
                    List(selection: $selection) {
                        ForEach(results.matches.indices, id: \.self) { index in
                            let passage = results.matches[index].passage
                            VStack(alignment: .leading) {
                                Text(passage.text).lineLimit(3)
                                Text(pageLabel(passage)).font(.caption).foregroundStyle(.secondary)
                            }
                            .tag(index)
                        }
                    }
                    if !results.complete {
                        Text("Refine your search to see other matches.")
                            .font(.callout).foregroundStyle(.secondary).padding(.bottom)
                    }
                } else if results != nil {
                    ContentUnavailableView.search(text: search?.query ?? "")
                } else if problem != nil {
                    ContentUnavailableView("Passages Unavailable", systemImage: "doc.text.magnifyingglass")
                } else if attachments == nil || search != nil {
                    ProgressView()
                } else if attachment == nil {
                    ContentUnavailableView("Choose a PDF", systemImage: "doc",
                                           description: Text("Select a PDF in the sidebar to search its text."))
                } else {
                    ContentUnavailableView("Find a Passage", systemImage: "magnifyingglass",
                                           description: Text("Search the selected PDF for words or a phrase."))
                }
            }
            .navigationTitle(source.title)
            .searchable(text: $query, placement: .toolbar, prompt: "Search PDF Text")
            .onSubmit(of: .search, submit)
        } detail: {
            if let selection, let results, results.matches.indices.contains(selection) {
                let passage = results.matches[selection].passage
                ScrollView {
                    VStack(alignment: .leading, spacing: 12) {
                        Text(source.title).font(.headline)
                        Text(pageLabel(passage)).foregroundStyle(.secondary)
                        Text(passage.text).textSelection(.enabled)
                        HStack {
                            if openPDF != nil, let page = passage.pdfPage, page > 0 {
                                Button("Open PDF at Page") { action = .open }
                            }
                            Button("Cite Passage") { action = .cite }
                                .disabled(passage.citePage == nil)
                        }
                        .disabled(action != nil)
                        if action != nil { ProgressView().controlSize(.small) }
                        if let citation { Text(citation).textSelection(.enabled) }
                        if let problem { Text(problem).foregroundStyle(.secondary) }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding()
                }
            } else if let problem {
                ContentUnavailableView("PDF Search Unavailable", systemImage: "exclamationmark.circle",
                                       description: Text(problem))
            } else {
                ContentUnavailableView("Select a Passage", systemImage: "text.quote")
            }
        }
        .task { await loadAttachments() }
        .task(id: searchAttempt) { await findPassages() }
        .task(id: action) { await performAction() }
        .onChange(of: attachment) {
            search = nil
            searchAttempt += 1
            results = nil
            selection = nil
            clearAction()
        }
        .onChange(of: selection) {
            clearAction()
            if results != nil { problem = nil }
        }
        .onDisappear {
            clearAction()
            problem = nil
        }
    }

    private func pageLabel(_ passage: LibraryPassage) -> String {
        if let page = passage.citePage { return String(localized: "Printed page \(page)") }
        return String(localized: "Printed page unknown")
    }

    private func loadAttachments() async {
        do {
            let files = try await engine.attachments(of: source)
            attachments = files
            attachment = files.first?.id
        } catch where !Task.isCancelled {
            problem = error.localizedDescription
        } catch {}
    }

    private func submit() {
        guard let file = attachments?.first(where: { $0.id == attachment }) else { return }
        let words = query.trimmingCharacters(in: .whitespacesAndNewlines)
        selection = nil
        results = nil
        clearAction()
        problem = nil
        search = words.isEmpty ? nil : LibraryPassageSearch(attachment: file, query: words)
        searchAttempt += 1
    }

    private func findPassages() async {
        guard let search else { return }
        do {
            let found = try await engine.find(search)
            guard self.search == search, attachment == search.attachment.id else { return }
            results = found
        } catch where !Task.isCancelled && self.search == search {
            problem = error.localizedDescription
            if case LibraryEvidenceError.changed = error {
                await refreshAttachments(for: search)
            }
        } catch {}
    }

    private func refreshAttachments(for search: LibraryPassageSearch) async {
        guard let files = try? await engine.attachments(of: source), !Task.isCancelled,
              self.search == search, attachment == search.attachment.id else { return }
        attachments = files
        if !files.contains(where: { $0.id == attachment }) {
            attachment = files.count == 1 ? files.first?.id : nil
        }
    }

    private func clearAction() {
        action = nil
        citation = nil
    }

    private func performAction() async {
        guard let action, let search, let results, let selection,
              results.matches.indices.contains(selection) else { return }
        let match = results.matches[selection]
        problem = nil
        defer {
            if self.action == action && !Task.isCancelled { self.action = nil }
        }
        do {
            switch action {
            case .open:
                let page = try await engine.page(for: match)
                guard !Task.isCancelled, self.search == search, attachment == page.attachment,
                      self.selection == selection else { return }
                try await openPDF?(page)
            case .cite:
                let text = try await engine.cite(match)
                guard !Task.isCancelled, self.search == search, attachment == search.attachment.id,
                      self.selection == selection else { return }
                citation = text
            }
        } catch where !Task.isCancelled && self.search == search && self.selection == selection {
            problem = error.localizedDescription
            if case LibraryEvidenceError.changed = error {
                self.results = nil
                await refreshAttachments(for: search)
            }
        } catch {}
    }
}
