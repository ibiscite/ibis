import CIbisNative
import SwiftUI

@MainActor
struct LibraryView: View {
    let source: LibrarySource
    let engine: LibraryEngine

    @State private var attachments: [LibraryAttachment]?
    @State private var attachment: String?
    @State private var query = ""
    @State private var search: LibraryPassageSearch?
    @State private var searchAttempt = 0
    @State private var results: LibraryPassages?
    @State private var selection: Int?
    @State private var action: Action?
    @State private var quoted: LibraryQuote?
    @State private var printedPage = ""
    @State private var copied = false
    @State private var preview: LibraryPagePreview?
    @State private var problem: String?

    private enum Action: Equatable {
        case preview, copyQuote
    }

    private var selectedAttachment: LibraryAttachment? {
        attachments?.first { $0.id == attachment }
    }

    private var hasSearchableAttachments: Bool {
        attachments?.contains { $0.text.canSearch } == true
    }

    private var currentResults: LibraryPassages? {
        guard selectedAttachment?.text.canSearch == true, search?.attachment.id == attachment else { return nil }
        return results
    }

    var body: some View {
        NavigationSplitView {
            List(attachments ?? [], selection: $attachment) { file in
                Label {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(file.title ?? PickerWords.text(.libraryPdf))
                        if let reason = file.text.unavailableReason {
                            Text(reason).font(.caption).foregroundStyle(.secondary)
                        }
                    }
                } icon: {
                    Image(systemName: "doc")
                }
                .accessibilityElement(children: .combine)
                .tag(file.id)
            }
            .navigationSplitViewColumnWidth(min: 176, ideal: 192, max: 280)
        } content: {
            Group {
                if attachments?.isEmpty == false,
                   !hasSearchableAttachments || selectedAttachment?.text.canSearch == false {
                    ContentUnavailableView(PickerWords.text(.librarySearchUnavailable), systemImage: "doc.text.magnifyingglass",
                                           description: hasSearchableAttachments
                                               ? Text(PickerWords.text(.libraryChooseSearchable))
                                               : Text(PickerWords.text(.libraryUnreadablePdfs)))
                } else if let results = currentResults, !results.matches.isEmpty {
                    VStack(alignment: .leading, spacing: 0) {
                        Text(source.title)
                            .font(.headline)
                            .accessibilityAddTraits(.isHeader)
                            .padding()
                        List(selection: $selection) {
                            ForEach(results.matches.indices, id: \.self) { index in
                                let passage = results.matches[index].passage
                                Button { selection = index } label: {
                                    VStack(alignment: .leading) {
                                        Text(passage.text).lineLimit(3)
                                        Text(pageLabel(passage)).font(.caption).foregroundStyle(.secondary)
                                    }
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .contentShape(Rectangle())
                                }
                                .buttonStyle(.plain)
                                .tag(index)
                            }
                        }
                        .listStyle(.inset)
                        if !results.complete {
                            Text(PickerWords.text(.libraryRefineSearch))
                                .font(.callout).foregroundStyle(.secondary).padding()
                        }
                    }
                } else if currentResults != nil {
                    ContentUnavailableView.search(text: search?.query ?? "")
                } else if problem != nil {
                    ContentUnavailableView(PickerWords.text(.libraryPassagesUnavailable), systemImage: "doc.text.magnifyingglass")
                } else if attachments == nil || search != nil {
                    ProgressView()
                } else if attachments?.isEmpty == true {
                    ContentUnavailableView(PickerWords.text(.libraryNoPdfs), systemImage: "doc")
                } else if attachment == nil {
                    ContentUnavailableView(PickerWords.text(.libraryChoosePdf), systemImage: "doc",
                                           description: Text(PickerWords.text(.libraryChoosePdfHint)))
                } else {
                    ContentUnavailableView(PickerWords.text(.libraryFindPassage), systemImage: "magnifyingglass",
                                           description: Text(PickerWords.text(.libraryFindPassageHint)))
                }
            }
            .navigationTitle(source.title)
            .searchable(text: $query, placement: .toolbar, prompt: Text(PickerWords.text(.librarySearchPdfText)))
            .onSubmit(of: .search, submit)
        } detail: {
            if let file = selectedAttachment, let reason = file.text.unavailableReason {
                VStack(alignment: .leading, spacing: 12) {
                    Text(file.title ?? PickerWords.text(.libraryPdf)).font(.headline)
                    Text(reason).foregroundStyle(.secondary)
                    passageActions(nil)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                .padding()
            } else if let selection, let results = currentResults, results.matches.indices.contains(selection) {
                let passage = results.matches[selection].passage
                ScrollView {
                    VStack(alignment: .leading, spacing: 12) {
                        Text(source.title).font(.headline)
                        Text(quoted?.notice ?? pageLabel(passage)).foregroundStyle(.secondary)
                        Text(passage.text).textSelection(.enabled)
                        passageActions(passage)
                        if action != nil { ProgressView().controlSize(.small) }
                        if let quoted {
                            if copied { Text(PickerWords.text(.libraryQuoteCopied)) }
                            if let text = quoted.text { Text(text).textSelection(.enabled) }
                        }
                        if let preview, let page = preview.pdfPage {
                            Divider()
                            Text(PickerWords.text(.libraryPdfPage, String(page))).font(.headline)
                            Text(preview.text).textSelection(.enabled)
                            if preview.cut == true {
                                Text(PickerWords.text(.libraryPreviewShortened)).foregroundStyle(.secondary)
                            }
                        }
                        if let problem { Text(problem).foregroundStyle(.secondary) }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding()
                }
            } else if let problem {
                ContentUnavailableView(PickerWords.text(.librarySearchUnavailable), systemImage: "exclamationmark.circle",
                                       description: Text(problem))
            } else {
                ContentUnavailableView(PickerWords.text(.librarySelectPassage), systemImage: "text.quote")
            }
        }
        .task { await loadAttachments() }
        .task(id: searchAttempt) { await findPassages() }
        .task(id: action) { await performAction() }
        .onChange(of: query) {
            if search != nil && query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                submit()
            }
        }
        .onChange(of: attachment) {
            search = nil
            searchAttempt += 1
            results = nil
            selection = nil
            clearAction()
            problem = nil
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

    private func passageActions(_ passage: LibraryPassage?) -> some View {
        VStack(alignment: .leading) {
            if let passage, passage.pdfPage != nil, passage.citePage == nil {
                TextField(PickerWords.text(.libraryPrintedPageField), text: $printedPage)
            }
            HStack {
                Button(PickerWords.text(.libraryReadPageText)) { action = .preview }
                    .disabled(passage?.pdfPage == nil)
                Button(PickerWords.text(.libraryCopyQuote)) { action = .copyQuote }
                    .disabled(passage?.pdfPage == nil || (passage?.citePage == nil && confirmedPage.isEmpty))
            }
        }
        .disabled(action != nil)
    }

    private var confirmedPage: String {
        printedPage.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private func pageLabel(_ passage: LibraryPassage) -> String {
        if let page = passage.citePage { return PickerWords.text(.libraryPrintedPage, page) }
        return PickerWords.text(.libraryPrintedPageUnknown)
    }

    private func loadAttachments() async {
        do {
            let files = try await engine.attachments(of: source)
            attachments = files
            attachment = (files.first { $0.text.canSearch } ?? files.first)?.id
        } catch where !Task.isCancelled {
            problem = error.localizedDescription
        } catch {}
    }

    private func submit() {
        guard let file = selectedAttachment, file.text.canSearch else { return }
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
            selection = found.matches.isEmpty ? nil : 0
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
            let searchable = files.filter { $0.text.canSearch }
            let candidates = searchable.isEmpty ? files : searchable
            attachment = candidates.count == 1 ? candidates.first?.id : nil
        }
    }

    private func clearAction() {
        action = nil
        quoted = nil
        copied = false
        printedPage = ""
        preview = nil
    }

    private func performAction() async {
        guard let action, let search, let results = currentResults, let selection,
              results.matches.indices.contains(selection) else { return }
        let match = results.matches[selection]
        problem = nil
        defer {
            if self.action == action && !Task.isCancelled { self.action = nil }
        }
        do {
            switch action {
            case .preview:
                let page = try await engine.preview(match)
                guard !Task.isCancelled, self.search == search, attachment == search.attachment.id,
                      self.selection == selection else { return }
                preview = page
            case .copyQuote:
                copied = false
                quoted = nil
                let page = confirmedPage
                let result = try await engine.quote(match, page: page.isEmpty ? nil : page)
                guard !Task.isCancelled, self.search == search, attachment == search.attachment.id,
                      self.selection == selection else { return }
                quoted = result
                if let text = result.text {
                    copied = withUtf8(text) { ibis_native_copy_text($0) }
                    if !copied { problem = PickerWords.text(.libraryCopyQuoteFailed) }
                }
            }
        } catch where !Task.isCancelled && self.search == search && self.selection == selection {
            problem = error.localizedDescription
            if case LibraryEvidenceError.changed = error {
                self.results = nil
                quoted = nil
                preview = nil
                await refreshAttachments(for: search)
            } else if case LibraryEvidenceError.referenceChanged = error {
                quoted = nil
            }
        } catch {}
    }
}
