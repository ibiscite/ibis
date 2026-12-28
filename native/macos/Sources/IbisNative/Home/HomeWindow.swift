import AppKit
import SwiftUI

@MainActor
final class HomeWindow: NSWindowController, NSWindowDelegate {
    private(set) var store: HomeStore
    private let closed: () -> Void

    init(store: HomeStore, additions: AiAdditions?, closed: @escaping () -> Void) {
        self.store = store
        self.closed = closed
        store.aiAdditions = additions
        let window = Self.window(showing: store)
        window.setContentSize(MacLayout.homeSize)
        super.init(window: window)
        window.center()
        adopt(window)
    }

    required init?(coder: NSCoder) { nil }

    private static func window(showing store: HomeStore) -> HomeKeyWindow {
        let content = NSHostingController(rootView: HomeRoot(store: store))
        content.sizingOptions = []
        // SwiftUI owns the title, subtitle and toolbar.
        content.sceneBridgingOptions = [.title, .toolbars]
        let window = HomeKeyWindow(
            contentRect: NSRect(origin: .zero, size: MacLayout.homeSize),
            styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
            backing: .buffered, defer: false
        )
        window.contentViewController = content
        window.title = PickerWords.text(.app)
        window.toolbarStyle = .unified
        window.contentMinSize = MacLayout.homeMinimumSize
        window.isReleasedWhenClosed = false
        return window
    }

    private func adopt(_ window: HomeKeyWindow) {
        window.pasteIntake = { [weak self] in self?.store.pasteIntake() == true }
        window.selectSection = { [weak self] in self?.store.select(index: $0) == true }
        window.findReferences = { [weak store] in
            guard let store, store.section == .library, let field = store.librarySearch else { return false }
            field.focus()
            return field.hasFocus
        }
        window.libraryKey = { [weak store] key in
            guard let store, store.section == .library, !store.busy else { return false }
            switch key {
            case "a":
                if store.library?.canSelectAll == true { store.selectAllLibraryItems() }
            case "i" where store.librarySelection != nil || store.libraryPane != nil: store.toggleReferencePane()
            case "r": store.refresh()
            case "z" where store.library?.undo != nil:
                store.libraryUndo()
            default: return false
            }
            return true
        }
        window.delegate = self
        store.window = window
    }

    /// Another library starts with nothing of the last one: no rows, choices, open questions, Undo or late answers.
    /// It gets a window of its own in the same place. Refilling the open one can send AppKit's layout of its toolbar
    /// round in circles until AppKit stops Ibis.
    func show(_ next: HomeStore) {
        guard let old = window else { return }
        next.replace(store)
        store = next
        // A file panel can stand on a form that stands on the window: close the innermost first.
        var sheets = [NSWindow]()
        while let sheet = (sheets.last ?? old).attachedSheet { sheets.append(sheet) }
        for sheet in sheets.reversed() { sheet.sheetParent?.endSheet(sheet, returnCode: .cancel) }

        let new = Self.window(showing: next)
        let content = new.contentViewController
        adopt(new)
        // AppKit moves what the earlier window showed into the one that takes its place.
        window = new
        if new.contentViewController !== content { new.contentViewController = content }
        let fullScreen = old.styleMask.contains(.fullScreen)
        if fullScreen { new.center() } else { new.setFrame(old.frame, display: false) }
        let wasKey = old.isKeyWindow
        if old.isMiniaturized {
            new.miniaturize(nil)
        } else if old.isVisible {
            new.order(.above, relativeTo: old.windowNumber)
            if wasKey { new.makeKey() }
            if fullScreen, !new.styleMask.contains(.fullScreen) { new.toggleFullScreen(nil) }
        }
        old.delegate = nil
        old.animationBehavior = .none
        old.close()
        Task { await next.load() }
    }

    override func showWindow(_ sender: Any?) {
        super.showWindow(sender)
        window?.makeKeyAndOrderFront(sender)
        Task { await store.load() }
    }

    func windowWillClose(_ notification: Notification) {
        store.close()
        closed()
    }
}

@MainActor
private final class HomeKeyWindow: NSWindow {
    var libraryKey: ((String) -> Bool)?
    var findReferences: (() -> Bool)?
    var pasteIntake: (() -> Bool)?
    var selectSection: ((Int) -> Bool)?

    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if attachedSheet == nil,
           event.modifierFlags.intersection([.command, .shift, .option, .control]) == .command,
           let key = event.charactersIgnoringModifiers {
            // Leave Undo to the Edit menu while typing, ahead of SwiftUI's receipt shortcut.
            if key == "z", firstResponder is NSTextView { return false }
            if !(firstResponder is NSTextView), libraryKey?(key) == true { return true }
            if key == "f", findReferences?() == true { return true }
            if key == "v", !(firstResponder is NSTextView), pasteIntake?() == true { return true }
            if let section = Int(key), selectSection?(section - 1) == true { return true }
        }
        return super.performKeyEquivalent(with: event)
    }
}

/// The Ibis window: the sidebar, the selected document or list, and the
/// toolbar. The window title names what is shown, once; the subtitle says
/// how it stands.
private struct HomeRoot: View {
    @State private var choosingStyle = false
    @State private var addingRecord = false
    @State private var columns = NavigationSplitViewVisibility.all
    @ObservedObject var store: HomeStore

    var body: some View {
        NavigationSplitView(columnVisibility: $columns) {
            HomeSidebar(store: store)
                .navigationSplitViewColumnWidth(min: MacLayout.homeSidebarWidth.lowerBound,
                                                ideal: MacLayout.homeSidebarWidth.upperBound,
                                                max: MacLayout.homeSidebarWidth.upperBound)
        } detail: {
            HomeContent(store: store)
                .navigationTitle(title)
                .navigationSubtitle(subtitle)
        }
        .foldsSidebar($columns, below: MacLayout.homeSidebarWidth.lowerBound + MacLayout.homeListMinimum
            + (store.section == .library && store.libraryPane != nil ? MacLayout.homeDetailsMinimum : 0))
        .dynamicTypeSize(store.readingSize.dynamicTypeSize)
        .toolbar { toolbar }
        .onChange(of: resultAnnouncement) {
            if !resultAnnouncement.isEmpty { NoticeHUD.announce(resultAnnouncement) }
        }
        .onChange(of: store.libraryAnnouncement) {
            if store.section == .library, let message = store.libraryAnnouncement { NoticeHUD.announce(message) }
        }
        .sheet(isPresented: $addingRecord) {
            if let model = store.model { RecordFields(store: store, cancel: model.words.cancel) }
        }
    }

    private var title: String {
        if store.section == .thisDocument {
            return store.document?.name ?? PickerWords.text(.app)
        }
        if let name = store.overview?.name, store.overview?.kind.isEmpty == false { return name }
        return store.model?.sections.first { $0.section == store.section }?.title ?? PickerWords.text(.app)
    }

    /// Empty results are shown in the body, but focus stays in the search field.
    private var resultAnnouncement: String {
        guard store.section == .library, let library = store.library else { return "" }
        return store.libraryRows.isEmpty ? library.matches : subtitle
    }

    private var subtitle: String {
        if store.section == .library, let library = store.library {
            let count = store.chosen.isEmpty ? (store.libraryRows.isEmpty ? "" : library.matches) :
                library.selectionLabel.replacingOccurrences(of: "%n", with: String(store.chosen.count))
            return [count, library.scope, library.note ?? ""].filter { !$0.isEmpty }.joined(separator: " · ")
        }
        guard store.section == .thisDocument, store.document != nil else { return "" }
        return store.reports[.thisDocument]?.message ?? ""
    }

    private var document: HomeDocument? { store.section == .thisDocument ? store.document : nil }

    /// The same items on every page from the first moment, and only their state changes. Items that come and go
    /// while the window is on screen can send AppKit's layout round in circles until it stops Ibis.
    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        let words = store.model?.words
        // A bridged searchable field has no independent disabled state in Documents.
        ToolbarItem(placement: .principal) {
            NativeTextField(text: store.libraryFilters.query, placeholder: PickerWords.text(.search),
                            style: .search, register: { store.librarySearch = $0 }, command: { selector in
                guard selector == #selector(NSResponder.cancelOperation(_:)) else { return false }
                if store.libraryFilters.query.isEmpty { store.window?.makeFirstResponder(nil) }
                else { store.setLibraryFilter(\.query, to: "") }
                return true
            }, change: { query in
                if store.section == .library, query != store.libraryFilters.query {
                    store.setLibraryFilter(\.query, to: query)
                }
            })
            .frame(minWidth: 110, idealWidth: 220, maxWidth: 300)
            .disabled(store.section != .library)
        }
        .visibilityPriority(.high)
        ToolbarItem(placement: .primaryAction) {
            let filter = store.library?.words.filter ?? ""
            Menu {
                if let library = store.library { LibraryFiltersMenu(store: store, library: library) }
            } label: {
                Label(filter, systemImage: store.filterValue.isEmpty ? "line.3.horizontal.decrease" : "line.3.horizontal.decrease.circle.fill")
            }
            .help(filter)
            .accessibilityValue(Text(store.filterValue))
            .menuIndicator(.hidden)
            .disabled(store.section != .library || store.library == nil)
        }
        ToolbarItem(placement: .primaryAction) {
            Menu {
                if let library = store.library, let words {
                    Button(words.addReference) { addingRecord = true }.disabled(!library.canAdd)
                    Button(words.startReferences) { store.startReferences?(NSApp.keyWindow) }
                    Button(words.pasteToAdd) { store.openAddReference() }.disabled(!library.canAdd)
                    Button(library.words.importFiles, action: store.chooseLibraryFiles).disabled(!library.canAdd)
                }
            } label: {
                Label(PickerWords.text(.verifyAdd), systemImage: "plus")
            }
            .help(PickerWords.text(.verifyAdd))
            .disabled(store.section != .library || store.library == nil || store.busy
                      || store.libraryLoading || store.libraryReadError != nil)
        }
        .visibilityPriority(.high)
        ToolbarSpacer(.fixed, placement: .primaryAction)
        ToolbarItem(placement: .primaryAction) {
            Button(words?.share ?? "", systemImage: "square.and.arrow.up", action: store.shareShown)
                .help(words?.share ?? "")
                .disabled(store.section != .library || store.libraryRows.isEmpty || store.libraryLoading
                          || store.busy || store.libraryReadError != nil)
        }
        ToolbarItem(placement: .primaryAction) {
            let cite = store.library?.words.cite ?? ""
            Button(cite, systemImage: "document.on.document") { store.copy(store.selectedItems, app: store.listApp) }
                .help(cite)
                .disabled(store.section != .library || store.chosen.isEmpty || store.busy || store.libraryLoading)
        }
        ToolbarItem(placement: .primaryAction) {
            Button(store.library?.words.details ?? "", systemImage: "sidebar.right", action: store.toggleReferencePane)
                .symbolVariant(store.libraryPane == nil ? .none : .fill)
                .help(store.library?.words.details ?? "")
                .disabled(store.section != .library || (store.librarySelection == nil && store.libraryPane == nil))
        }
        .visibilityPriority(.high)
        ToolbarItem(placement: .primaryAction) {
            Menu {
                if let document, let words {
                    HomeListActions(store: store, words: words, choosingStyle: $choosingStyle)
                    HomeDocumentActions(store: store, document: document, words: words)
                    if let check = document.checkAction {
                        Divider()
                        HomeActionButton(store: store, action: check)
                    }
                } else if store.section == .library, let library = store.library {
                    HomeLibraryActions(store: store, library: library, choosingStyle: $choosingStyle)
                }
            } label: {
                Label(PickerWords.text(.actionsTitle), systemImage: "ellipsis.circle")
            }
            .menuIndicator(.hidden)
            .popover(isPresented: $choosingStyle) {
                if let words {
                    CitationStyleSearch(prompt: words.searchStyles, defaultLabel: words.defaultStyle,
                                        selection: $store.style, search: store.citationStyles, choosing: $choosingStyle)
                }
            }
            .help(PickerWords.text(.actionsTitle))
            .disabled(store.busy || (document == nil && (store.section != .library || store.library == nil)))
        }
        .visibilityPriority(.high)
    }
}

struct HomeListActions: View {
    @ObservedObject var store: HomeStore
    let words: HomeWords
    @Binding var choosingStyle: Bool

    var body: some View {
        let library = store.section == .library
        let empty = library ? store.libraryRows.isEmpty || store.libraryLoading : store.shownItems.isEmpty
        Button(words.copyBibliography, action: store.copyBibliography)
            .disabled(empty || (!library && store.bibliography == nil))
        Button([words.citationStyle, store.style?.label].compactMap { $0 }.joined(separator: " · ")) {
            choosingStyle = true
        }
        Button(words.share, action: store.shareShown)
            .disabled(library ? empty || store.libraryReadError != nil : store.reports[.thisDocument]?.tools?.pack == nil)
        if library {
            Menu(words.exportReferences) {
                HomeExportOptions(choices: store.model?.exports ?? []) { store.exportReferences(store.selectedItems, choice: $0) }
            }.disabled(empty)
        }
    }
}

private struct HomeDocumentActions: View {
    @ObservedObject var store: HomeStore
    let document: HomeDocument
    let words: HomeWords

    var body: some View {
        if let tools = store.reports[.thisDocument]?.tools, !tools.exports.isEmpty {
            Menu(words.exportReferences) {
                Text(tools.summary)
                HomeExportOptions(choices: tools.exports, export: store.exportDocument)
            }
            if let finish = tools.finish {
                Button(words.finishDocument) { store.finishDocument(finish) }
            }
        }
        let actions = document.actions.filter { $0 != document.checkAction }
        if !actions.isEmpty {
            Divider()
            HomeActionList(store: store, actions: actions)
        }
    }
}
