import SwiftUI

extension HomeStore {
    var librarySummary: String {
        guard let library else { return "" }
        let count = chosen.isEmpty || libraryRows.isEmpty ? library.matches :
            library.selectionLabel.replacingOccurrences(of: "%n", with: String(chosen.count))
        return [count, library.scope, library.note ?? ""].filter { !$0.isEmpty }.joined(separator: " · ")
    }
}

/// The Library: one list that fills the window, with details beside it.
struct HomeLibraryBrowser: View {
    @ObservedObject var store: HomeStore
    @State private var removal: HomeLibraryRow?
    @FocusState private var listFocused: Bool
    @Environment(\.appearsActive) private var active
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        if let library = store.library {
            GeometryReader { space in
                let narrow = MacLayout.needsBack(space.size.width, large: size > .large)
                HStack(spacing: 0) {
                    if !narrow || store.libraryPane == nil {
                        browser(library)
                            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                            .safeAreaInset(edge: .bottom, spacing: 0) { notices }
                    }
                    if store.libraryPane != nil {
                        if !narrow { Divider() }
                        VStack(alignment: .leading) {
                            if narrow {
                                Button(SettingsDeclaration.text("home-local-back"), systemImage: "chevron.backward") { store.libraryPane = nil }
                                    .padding([.top, .horizontal])
                            }
                            if store.libraryPane == .card {
                                Button(PickerWords.text(.done)) { store.libraryPane = nil }
                                    .keyboardShortcut(.cancelAction)
                                if let card = store.libraryCard {
                                    ScrollView {
                                        HomeCardView(store: store, card: card, inline: true, section: .library)
                                            .id(card.base)
                                            .padding()
                                    }
                                } else if let failure = store.messages[.library] {
                                    Text(failure)
                                } else { ProgressView() }
                            } else if let row = library.selected, row.item == store.librarySelection {
                                details(row, library).id(row.item)
                            } else if let problem = store.libraryReadError, !store.libraryLoading {
                                ContentUnavailableView {
                                    Label(problem, systemImage: "exclamationmark.triangle")
                                } actions: {
                                    Button(SettingsDeclaration.text("home-refresh"), action: store.refresh)
                                }
                            } else { ProgressView() }
                        }
                        .frame(width: narrow ? nil : min(360, space.size.width - MacLayout.homeListMinimum - 1))
                        .frame(maxHeight: .infinity, alignment: .topLeading)
                        .onExitCommand { store.libraryPane = nil }
                    }
                }
                .safeAreaInset(edge: .bottom, spacing: 0) {
                    if narrow && store.libraryPane != nil { notices }
                }
            }
            .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
                if store.section == .library, store.libraryPane == .card, let card = store.libraryCard, !store.busy {
                    store.run(.card(act: .refresh, revision: card.base, typed: []), in: .library)
                }
            }
            .onChange(of: store.libraryPane) { old, pane in
                if old == .card, pane == nil, store.libraryCard == nil, store.busy { store.cancel() }
                if pane == nil, store.section == .library, !store.showingLibraryCheck, store.librarySearch?.hasFocus != true {
                    listFocused = true
                }
            }
            .onChange(of: store.libraryFocusRequest) {
                if store.section == .library, !store.showingLibraryCheck { listFocused = true }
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
                Button(SettingsDeclaration.text("home-refresh"), action: store.refresh)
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
                    .buttonStyle(.glass)
            }
            if let review = store.inlineReview() {
                ReviewChangesView(store: store, review: review)
                    .id(review.id)
                    .padding(DesignTokens.gapSection)
                    .background(.background, in: .rect(cornerRadius: DesignTokens.radiusCard))
                    .overlay { RoundedRectangle(cornerRadius: DesignTokens.radiusCard).strokeBorder(Color(nsColor: .separatorColor)) }
            } else {
                LibraryNoticeView(store: store)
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
                VStack(spacing: DesignTokens.gapRelated) {
                    if list != nil { Text(library.matches) }
                    if searching { Text(library.query.query).lineLimit(3).textSelection(.enabled) }
                }
                .foregroundStyle(supportingInk)
            } actions: {
                if let list, list.count == 0 {
                    Button(SettingsDeclaration.text("home-library"), systemImage: "books.vertical") { store.visitLibrary(nil) }
                } else if store.libraryFilters != HomeStore.LibraryFilters() {
                    Button(SettingsDeclaration.text("home-local-clear-filters"), systemImage: "xmark.circle") {
                        if let list { store.show(list.id) }
                        else { store.clearFilters() }
                    }
                } else if library.canAdd {
                    Button(SettingsDeclaration.text("home-add-reference"), systemImage: "plus") { store.openAddReference() }
                        .primaryActionStyle()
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
                let highlighted = active && listFocused && store.chosen.contains(row.item)
                let ink = MacLayout.selectionInk(highlighted, otherwise: supportingInk)
                HStack(spacing: DesignTokens.gapGroup) {
                    let icon = Image(systemName: row.hasPdf ? "doc.richtext.fill" : "text.document")
                        .font(.title2)
                        .foregroundStyle(row.hasPdf ? MacLayout.selectionInk(highlighted, otherwise: .accentColor) : ink)
                        .frame(width: MacLayout.iconWidth + DesignTokens.gapRelated, height: MacLayout.iconWidth + DesignTokens.gapRelated)
                        .background((row.hasPdf && !highlighted ? Color.accentColor : Color.primary).opacity(MacLayout.hoverOpacity),
                                    in: RoundedRectangle(cornerRadius: DesignTokens.gapRelated))
                    if row.hasPdf {
                        Button { store.openPreview?(row.item) } label: { icon }
                            .buttonStyle(.plain)
                            .help(PickerWords.text(.previewOpen))
                            .accessibilityLabel(SettingsDeclaration.text("home-local-pdf"))
                            .accessibilityHint(Text(verbatim: "\(PickerWords.text(.previewOpen)) · \(row.title)"))
                            .disabled(store.busy || store.libraryLoading || store.libraryReadError != nil)
                    } else {
                        icon.accessibilityHidden(true)
                    }
                    VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                        Text(row.title).macTextStyle(.headline).lineLimit(size > .large ? 3 : 2)
                            .help(row.title)
                        if !row.metadata.isEmpty {
                            Text(row.metadata).macTextStyle(.callout).foregroundStyle(ink)
                                .lineLimit(row.showKey ? nil : 2).help(row.metadata)
                        }
                        if let review = row.toReview {
                            Text(review.detail).macTextStyle(.callout).foregroundStyle(ink)
                                .lineLimit(2).help(review.detail)
                        }
                    }
                    Spacer(minLength: 0)
                    if let review = row.toReview {
                        Button(PickerWords.text(.aiKeep)) { store.aiAdditions?.review(.keep(id: review.id)) }
                        Button(PickerWords.text(.aiRemove), role: .destructive) { removal = row }
                    } else {
                        let inspecting = store.libraryPane == .reference && store.librarySelection == row.item
                        Button(SettingsDeclaration.text("home-local-details"), systemImage: "info.circle") {
                            if inspecting { store.toggleReferencePane() }
                            else { store.openReferencePane(row.item) }
                        }
                        .labelStyle(.iconOnly)
                        .buttonStyle(.borderless)
                        .symbolVariant(inspecting ? .fill : .none)
                        .font(.title3)
                        .foregroundStyle(inspecting && !highlighted ? Color.accentColor : ink)
                        .help(SettingsDeclaration.text("home-local-details"))
                        .accessibilityHint(row.title)
                        .disabled(store.busy)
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
            }
            // A click can cancel a page while the bottom of the list stays visible.
            // Resume once the detail request finishes, without requiring another scroll.
            if store.libraryRows.count < library.total, store.libraryReadError == nil {
                ProgressView().controlSize(.small)
                    .frame(maxWidth: .infinity)
                    .selectionDisabled()
                    .onChange(of: store.libraryLoading, initial: true) { _, loading in
                        if !loading { store.moreLibraryItems() }
                    }
            }
        }
        .listStyle(.inset)
        .safeAreaInset(edge: .top, spacing: 0) {
            HStack {
                Text(store.librarySummary).macTextStyle(.callout).monospacedDigit()
                    .foregroundStyle(store.chosen.isEmpty ? supportingInk : Color.primary)
                    .fontWeight(store.chosen.isEmpty ? .regular : .medium)
                    .lineLimit(2).help(store.librarySummary)
                Spacer()
                if !store.filterValue.isEmpty {
                    Button(SettingsDeclaration.text("home-local-clear-filters"), systemImage: "xmark.circle", action: store.clearFilters)
                        .buttonStyle(.borderless).fixedSize()
                }
            }
            .padding(.horizontal, DesignTokens.gapSection)
            .padding(.vertical, DesignTokens.gapRelated)
            .background(.bar)
        }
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
                        if index != 0 || property.label != SettingsDeclaration.text("home-local-title") {
                            if index == 0 || row.details[index - 1].label != property.label {
                                Text(property.label).macTextStyle(.subheadline).fontWeight(.semibold)
                                    .foregroundStyle(supportingInk)
                                    .accessibilityAddTraits(.isHeader)
                                    .padding(.top, index > 1 ? DesignTokens.gapGroup : 0)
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
                Button(SettingsDeclaration.text("home-local-cite"), systemImage: "document.on.document") { store.copy(items, app: store.listApp) }
                    .primaryActionStyle()
            } else {
                Button(SettingsDeclaration.text("home-local-cite")) { store.copy(items, app: store.listApp) }
            }
            if let row, row.hasPdf {
                Button(PickerWords.text(.previewOpen)) { store.openPreview?(row.item) }
            } else if let row = inspected, row.canOpen {
                Button(SettingsDeclaration.text("home-open-reference")) { store.openReference(row.item) }
            } else if let row = inspected, row.canAttach {
                Button(library.attachPdf) { store.attachPdf(to: row) }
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
        if let row, store.model != nil {
            if row.canOpen && (inspected == nil || row.hasPdf) { Button(SettingsDeclaration.text("home-open-reference")) { store.openReference(row.item) } }
            if row.canAttach && (inspected == nil || row.hasPdf || row.canOpen) { Button(library.attachPdf) { store.attachPdf(to: row) } }
        }
        ForEach(library.onReferences) { ability in
            Button(ability.title) { store.start(ability, on: items) }.disabled(store.busy)
        }
        if !toolbar, let model = store.model {
            Menu(SettingsDeclaration.text("home-export-references")) {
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
        if let keepAll = library.keepAll {
            Button(PickerWords.text(.aiKeepAll)) { store.aiAdditions?.review(keepAll) }
        }
        HomeReferenceActions(store: store, library: library, items: store.selectedItems, toolbar: true)
        Button(SettingsDeclaration.text("home-local-select-all"), action: store.selectAllLibraryItems).disabled(!library.canSelectAll)
        ForEach(library.abilities) { ability in
            Button(ability.title) { store.show(ability) }.disabled(store.busy)
        }
        if let undo = library.undo {
            Button(undo.label) { store.changeLibrary(.undo(change: undo.change)) }
        }
        if store.model != nil {
            Divider()
            let empty = store.libraryRows.isEmpty || store.libraryLoading
            Button(SettingsDeclaration.text("session-copy"), action: store.copyBibliography)
                .disabled(empty)
            Button([SettingsDeclaration.text("home-citation-style"), store.style?.label].compactMap { $0 }.joined(separator: " · ")) {
                choosingStyle = true
            }
            Button(SettingsDeclaration.text("home-share-action"), action: store.shareShown)
                .disabled(!store.canShareShown)
            Menu(SettingsDeclaration.text("home-export-references")) {
                HomeExportOptions(choices: store.model?.exports ?? []) { store.exportReferences(store.selectedItems, choice: $0) }
            }.disabled(empty)
        }
        if let overview = store.overview {
            Divider()
            HomeActionList(store: store, actions: overview.actions)
            if store.reports[.library] != nil {
                Button(SettingsDeclaration.text("home-check-results"), action: store.showLibraryCheck)
            }
            if !overview.actions.isEmpty { Text(overview.checked) }
        }
        Divider()
        if store.model != nil { Button(SettingsDeclaration.text("home-refresh"), action: store.refresh) }
    }
}

extension AbilityOffer: Identifiable {}

/// What Check Library found, each with the one action that helps.
struct HomeCheckResults: View {
    @ObservedObject var store: HomeStore

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Button(SettingsDeclaration.text("home-local-back"), systemImage: "chevron.backward") {
                store.leaveLibraryCheck(restoreFocus: true)
            }
            .keyboardShortcut(.cancelAction)
            .padding()
            Form {
                if let message = store.messages[.library] {
                    Text(message).textSelection(.enabled)
                }
                if let report = store.reports[.library] {
                    Section {
                        VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
                            Text(report.message).macTextStyle(.headline).textSelection(.enabled)
                            if let note = report.note {
                                Text(note).macTextStyle(.callout).foregroundStyle(supportingInk)
                            }
                        }
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(.vertical, DesignTokens.gapTight)
                    }
                    if let review = store.inlineReview() {
                        Section {
                            ReviewChangesView(store: store, review: review).id(review.id)
                        }
                    }
                    if !report.findings.isEmpty {
                        Section(SettingsDeclaration.text("home-needs-attention")) {
                            ForEach(Array(report.findings.enumerated()), id: \.offset) { index, finding in
                                HomeFindingRow(store: store, index: index, finding: finding)
                            }
                        }
                    }
                } else if store.messages[.library] == nil {
                    ProgressView()
                }
            }
            .formStyle(.grouped)
        }
    }
}

struct LibraryFiltersMenu: View {
    @ObservedObject var store: HomeStore
    let library: HomeLibraryView

    var body: some View {
        let sort = SettingsDeclaration.text("home-local-sort")
        Menu(sort) {
            Picker(sort, selection: Binding<HomeLibrarySort>(
                get: { library.sort },
                set: { store.setLibraryFilter(\.sort, to: $0) }
            )) {
                ForEach(library.sorts, id: \.sort) { Text($0.title).tag($0.sort) }
            }
            .pickerStyle(.inline)
        }
        Divider()
        // Document history, tags and collections can add hundreds of choices.
        // Keep them in one submenu so year, PDF and reset are always in reach.
        Picker(SettingsDeclaration.text("home-local-show"), selection: filter(\.list)) {
            Text(SettingsDeclaration.text("home-local-all")).tag(nil as HomeLibraryListId?)
            ForEach(library.lists, id: \.id) { list in
                Text("\(list.title) (\(list.count))").tag(Optional(list.id))
            }
        }
        if library.sources.count > 1 {
            Picker(SettingsDeclaration.text("local-origin"), selection: filter(\.source)) {
                Text(SettingsDeclaration.text("home-local-all")).tag(nil as String?)
                ForEach(library.sources, id: \.id) { Text($0.name).tag(Optional($0.id)) }
            }
        }
        Picker(SettingsDeclaration.text("home-local-year"), selection: filter(\.year)) {
            Text(SettingsDeclaration.text("home-local-all")).tag(nil as String?)
            ForEach(library.years, id: \.self) { Text($0).tag(Optional($0)) }
        }
        if library.knowsPdfs {
            Picker(SettingsDeclaration.text("picker-row-files"), selection: filter(\.pdf)) {
                Text(SettingsDeclaration.text("home-local-all")).tag(nil as HomeLibraryPdf?)
                Text(SettingsDeclaration.text("home-local-with-pdf")).tag(Optional(HomeLibraryPdf.with))
                Text(SettingsDeclaration.text("home-local-without-pdf")).tag(Optional(HomeLibraryPdf.without))
            }
        }
        Divider()
        Button(SettingsDeclaration.text("home-local-clear-filters"), action: store.clearFilters)
            .disabled(store.libraryFilters == HomeStore.LibraryFilters())
    }

    private func filter<Value>(_ key: WritableKeyPath<HomeStore.LibraryFilters, Value>) -> Binding<Value> {
        Binding(get: { store.libraryFilters[keyPath: key] },
                set: { store.setLibraryFilter(key, to: $0) })
    }
}

private struct LibraryNoticeView: View {
    @ObservedObject var store: HomeStore
    @State private var hovering = false
    @FocusState private var focused: Bool

    var body: some View {
        Group {
            if store.busy && !store.showingSheet {
                HStack {
                    ProgressView().controlSize(.small)
                    if let job = store.job {
                        Text(job.status)
                        if job.cancellable { Button(SettingsDeclaration.text("home-cancel"), action: store.cancel) }
                    }
                }
            } else if let problem = store.libraryProblem {
                HStack {
                    Label(problem, systemImage: "exclamationmark.triangle").textSelection(.enabled)
                    Button(SettingsDeclaration.text("home-refresh"), action: store.refresh)
                    close
                }
            } else if let notice = store.libraryNotice {
                HStack {
                    Text(notice.text).textSelection(.enabled)
                    if let path = notice.file {
                        Menu(URL(fileURLWithPath: path).lastPathComponent) {
                            Button(SettingsDeclaration.text("home-open-document")) { store.openDocument(path) }
                            Button(SettingsDeclaration.text("home-reveal-file")) { store.reveal(path) }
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
        .glassEffect(.regular, in: .rect(cornerRadius: DesignTokens.radiusCard))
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
