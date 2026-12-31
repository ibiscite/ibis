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
        window.store = store
        window.press = { [weak store] in store?.press($0, typing: $1) == true }
        window.delegate = self
        store.window = window
    }

    /// Brings an open form to the front, and says whether there is one.
    func showForm() -> Bool {
        guard store.showingSheet || window?.attachedSheet != nil else { return false }
        showWindow(nil)
        NSApp.activate()
        return true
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
        if !sheets.isEmpty { HomeStore.sayLibrarySwitched() }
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

    func windowShouldClose(_ sender: NSWindow) -> Bool { !store.saving && !FormHold.shared.hold(on: sender) }

    func windowWillClose(_ notification: Notification) {
        store.close()
        closed()
    }
}

@MainActor
final class HomeKeyWindow: NSWindow {
    var press: ((NSEvent, Bool) -> Bool)?
    weak var store: HomeStore?

    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        let typing = firstResponder is NSTextView
        if attachedSheet == nil, press?(event, typing) == true { return true }
        // Leave Undo to the Edit menu while typing, ahead of SwiftUI's receipt shortcut.
        if typing, event.modifierFlags.intersection(.deviceIndependentFlagsMask).subtracting(.capsLock) == .command,
           event.shortcutCharacter == "z" { return false }
        return super.performKeyEquivalent(with: event)
    }
}

/// The Ibis window: the sidebar, the selected document or list, and the
/// toolbar. Each list shows its own count and filters beside the rows.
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
        }
        .foldsSidebar($columns, below: MacLayout.homeSidebarWidth.lowerBound + MacLayout.homeListMinimum
            + (browsingLibrary && store.libraryPane != nil ? MacLayout.homeDetailsMinimum : 0))
        .dynamicTypeSize(store.readingSize.dynamicTypeSize)
        .toolbar { toolbar }
        .onChange(of: store.librarySummary) { _, summary in
            if store.section == .library, !summary.isEmpty { NoticeHUD.announce(summary) }
        }
        .onChange(of: store.libraryAnnouncement) {
            if store.section == .library, let message = store.libraryAnnouncement { NoticeHUD.announce(message) }
        }
        .onChange(of: store.librarySearchRequest) {
            // The toolbar field is enabled when the Library page is drawn.
            DispatchQueue.main.async {
                if store.section == .library, store.window?.attachedSheet == nil {
                    store.librarySearch?.focus()
                }
            }
        }
        .sheet(isPresented: $addingRecord) {
            if store.model != nil { RecordFields(store: store, cancel: SettingsDeclaration.text("home-cancel")).saysWhenHeld() }
        }
    }

    private var title: String {
        if store.section == .thisDocument {
            return store.document?.name ?? PickerWords.text(.app)
        }
        if store.showingLibraryCheck { return SettingsDeclaration.text("home-check-library") }
        if let name = store.overview?.name, store.overview?.kind.isEmpty == false { return name }
        return store.model?.sections.first { $0.section == store.section }?.title ?? PickerWords.text(.app)
    }

    private var document: HomeDocument? { store.section == .thisDocument ? store.document : nil }
    private var browsingLibrary: Bool { store.section == .library && !store.showingLibraryCheck }

    /// The same items on every page from the first moment, and only their state changes. Items that come and go
    /// while the window is on screen can send AppKit's layout round in circles until it stops Ibis.
    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        ToolbarItem(id: "ibis.check-back", placement: .navigation) {
            let back = SettingsDeclaration.text("home-local-back")
            Button(back, systemImage: "chevron.backward") { store.leaveLibraryCheck(restoreFocus: true) }
                .labelStyle(.iconOnly)
                .help(back)
                .keyboardShortcut(.cancelAction)
                .disabled(!store.showingLibraryCheck)
        }
        .hidden(!store.showingLibraryCheck)
        // Keep the search field mounted so returning to the Library preserves its query and focus target.
        ToolbarItem(placement: .principal) {
            NativeTextField(text: store.libraryFilters.query, placeholder: PickerWords.text(.search),
                            register: { store.librarySearch = $0 }, command: { selector in
                guard selector == #selector(NSResponder.cancelOperation(_:)) else { return false }
                if store.libraryFilters.query.isEmpty { store.window?.makeFirstResponder(nil) }
                else { store.setLibraryFilter(\.query, to: "") }
                return true
            }, change: { query in
                if browsingLibrary, query != store.libraryFilters.query {
                    store.setLibraryFilter(\.query, to: query)
                }
            })
            .frame(minWidth: 110, idealWidth: 190, maxWidth: 300)
            .disabled(!browsingLibrary)
            .opacity(browsingLibrary ? 1 : 0)
            .accessibilityHidden(!browsingLibrary)
            .overlay {
                if document != nil {
                    let label = SettingsDeclaration.text("home-citation-style")
                    Button { choosingStyle = true } label: {
                        HStack(spacing: DesignTokens.gapRelated) {
                            Image(systemName: "textformat")
                            Text(store.style?.label ?? label).lineLimit(1).truncationMode(.middle)
                            Image(systemName: "chevron.down").imageScale(.small).foregroundStyle(supportingInk)
                        }
                    }
                    .help(label)
                    .accessibilityLabel(label)
                    .accessibilityValue(store.style?.label ?? SettingsDeclaration.text("settings-format-default"))
                    .disabled(store.busy || store.model == nil)
                }
            }
            .popover(isPresented: $choosingStyle) {
                CitationStyleSearch(prompt: SettingsDeclaration.text("palette-search-formats"),
                                    defaultLabel: SettingsDeclaration.text("settings-format-default"),
                                    selection: $store.style, search: store.citationStyles, choosing: $choosingStyle)
            }
        }
        .visibilityPriority(.high)
        .hidden(store.showingLibraryCheck)
        ToolbarItem(id: "ibis.filter", placement: .primaryAction) {
            let filtering = store.section == .library
            let label = filtering ? SettingsDeclaration.text("home-local-filter") : SettingsDeclaration.text("home-export-references")
            let tools = store.reports[.thisDocument]?.tools
            Menu {
                if filtering, let library = store.library {
                    LibraryFiltersMenu(store: store, library: library)
                } else if let tools {
                    Text(tools.summary)
                    HomeExportOptions(choices: tools.exports, export: store.exportDocument)
                }
            } label: {
                let filter = store.filterValue.isEmpty ? "line.3.horizontal.decrease" : "line.3.horizontal.decrease.circle.fill"
                Label(label, systemImage: filtering ? filter : "arrow.up.doc")
            }
            .help(label)
            .menuIndicator(.hidden)
            .accessibilityLabel(Text(label))
            .accessibilityValue(Text(filtering ? store.filterValue : ""))
            .disabled(filtering ? store.library == nil : store.busy || tools?.exports.isEmpty != false)
        }
        .visibilityPriority(.high)
        .hidden(store.showingLibraryCheck)
        ToolbarItem(id: "ibis.add", placement: .primaryAction) {
            ZStack {
                if store.section == .thisDocument {
                    Button(SettingsDeclaration.text("home-choose-document"), systemImage: "doc.badge.plus", action: store.chooseDocument)
                        .help(SettingsDeclaration.text("home-choose-document"))
                        .disabled(store.busy)
                } else {
                    libraryAdd
                }
            }
            .labelStyle(.iconOnly)
        }
        .visibilityPriority(.high)
        .hidden(store.showingLibraryCheck)
        ToolbarSpacer(.fixed, placement: .primaryAction)
            .hidden(store.showingLibraryCheck)
        ToolbarItem(placement: .primaryAction) {
            Button(SettingsDeclaration.text("home-share-action"), systemImage: "square.and.arrow.up", action: store.shareShown)
                .help(SettingsDeclaration.text("home-share-action"))
                .disabled(!store.canShareShown)
        }
        .hidden(store.showingLibraryCheck)
        ToolbarItem(placement: .primaryAction) {
            let library = store.section == .library
            let label = library ? SettingsDeclaration.text("home-local-cite") : SettingsDeclaration.text("session-copy")
            Button(label, systemImage: "document.on.document") {
                if library { store.copy(store.selectedItems, app: store.listApp) }
                else { store.copyBibliography() }
            }
            .help(label)
            .disabled(store.busy || (library ? store.chosen.isEmpty || store.libraryLoading
                || store.libraryReadError != nil : store.bibliography == nil))
        }
        .hidden(store.showingLibraryCheck)
        ToolbarItem(id: "ibis.inspect", placement: .primaryAction) {
            ZStack {
                if let check = document?.checkAction {
                    HomeActionButton(store: store, action: check, symbol: "checklist")
                } else {
                    Button(SettingsDeclaration.text("home-local-details"), systemImage: "sidebar.right", action: store.toggleReferencePane)
                        .symbolVariant(store.libraryPane == nil ? .none : .fill)
                        .help(SettingsDeclaration.text("home-local-details"))
                        .disabled(store.section != .library || (store.librarySelection == nil && store.libraryPane == nil))
                }
            }
            .labelStyle(.iconOnly)
        }
        .visibilityPriority(.high)
        .hidden(store.showingLibraryCheck)
        ToolbarItem(placement: .primaryAction) {
            Menu {
                if let document, store.model != nil {
                    HomeDocumentActions(store: store, document: document)
                } else if store.section == .library, let library = store.library {
                    HomeLibraryActions(store: store, library: library, choosingStyle: $choosingStyle)
                }
            } label: {
                Label(PickerWords.text(.actionsTitle), systemImage: "ellipsis.circle")
            }
            .menuIndicator(.hidden)
            .accessibilityLabel(Text(PickerWords.text(.actionsTitle)))
            .help(PickerWords.text(.actionsTitle))
            .disabled(store.busy || (document == nil && (store.section != .library || store.library == nil)))
        }
        .visibilityPriority(.high)
        .hidden(store.showingLibraryCheck)
    }

    private var libraryAdd: some View {
        Menu {
            if let library = store.library, store.model != nil {
                Button(SettingsDeclaration.text("home-add-reference")) { addingRecord = true }.disabled(!library.canAdd)
                Button(SettingsDeclaration.text("home-start-references")) { store.startReferences?(NSApp.keyWindow) }
                Button(SettingsDeclaration.text("home-paste-to-add")) { store.openAddReference() }.disabled(!library.canAdd)
                Button(SettingsDeclaration.text("home-local-import")) { store.chooseLibraryFiles() }.disabled(!library.canAdd)
                Button(SettingsDeclaration.text("intake-folder")) { store.chooseLibraryFiles(folder: true) }.disabled(!library.canAdd)
            }
        } label: {
            Label(PickerWords.text(.verifyAdd), systemImage: "plus")
        }
        .help(PickerWords.text(.verifyAdd))
        .disabled(store.library == nil || store.busy
                  || store.libraryLoading || store.libraryReadError != nil)
    }
}

private struct HomeDocumentActions: View {
    @ObservedObject var store: HomeStore
    let document: HomeDocument

    var body: some View {
        Button(SettingsDeclaration.text("home-save-bibliography"), action: store.saveBibliography)
            .disabled(!store.canShareShown)
        if let finish = store.reports[.thisDocument]?.tools?.finish {
            Button(SettingsDeclaration.text("home-finish-document")) { store.finishDocument(finish) }
        }
        let actions = document.actions.filter { $0 != document.checkAction }
        if !actions.isEmpty {
            Divider()
            HomeActionList(store: store, actions: actions)
        }
    }
}
