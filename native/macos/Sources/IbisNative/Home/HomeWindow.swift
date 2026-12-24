import AppKit
import SwiftUI

@MainActor
final class HomeWindow: NSWindowController, NSWindowDelegate {
    private(set) var store: HomeStore
    /// The window's one content for as long as it is open: another library changes what is inside it.
    /// A new controller in an open window can send AppKit's layout round in circles until it stops Ibis.
    private let content: NSHostingController<HomeRoot>
    private let closed: () -> Void

    init(store: HomeStore, additions: AiAdditions?, closed: @escaping () -> Void) {
        self.store = store
        self.closed = closed
        content = NSHostingController(rootView: HomeRoot(store: store, additions: AiAdditionsObserver(additions)))
        content.sizingOptions = []
        // SwiftUI owns the title, subtitle and toolbar.
        content.sceneBridgingOptions = [.title, .toolbars]
        store.aiAdditions = additions
        let window = HomeKeyWindow(
            contentRect: NSRect(origin: .zero, size: MacLayout.homeSize),
            styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
            backing: .buffered, defer: false
        )
        window.contentViewController = content
        window.title = PickerWords.text(.app)
        window.toolbarStyle = .unified
        window.contentMinSize = MacLayout.homeMinimumSize
        window.setContentSize(MacLayout.homeSize)
        window.isReleasedWhenClosed = false
        super.init(window: window)
        window.pasteIntake = { [weak self] in self?.store.pasteIntake() == true }
        window.selectSection = { [weak self] in self?.store.select(index: $0) == true }
        store.window = window
        window.delegate = self
        window.center()
    }

    required init?(coder: NSCoder) { nil }

    /// Another library starts with nothing of the last one: no rows, choices, open questions, Undo or late answers.
    func show(_ next: HomeStore) {
        guard let window else { return }
        next.replace(store)
        store = next
        next.window = window
        content.rootView = HomeRoot(store: next, additions: content.rootView.additions)
        // A file panel can stand on a form that stands on the window: close the innermost first.
        var sheets = [NSWindow]()
        while let sheet = (sheets.last ?? window).attachedSheet { sheets.append(sheet) }
        for sheet in sheets.reversed() { sheet.sheetParent?.endSheet(sheet, returnCode: .cancel) }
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
    var pasteIntake: (() -> Bool)?
    var selectSection: ((Int) -> Bool)?

    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if attachedSheet == nil, !(firstResponder is NSTextView),
           event.modifierFlags.intersection([.command, .shift, .option, .control]) == .command,
           event.charactersIgnoringModifiers == "v", pasteIntake?() == true {
            return true
        }
        if attachedSheet == nil,
           event.modifierFlags.intersection([.command, .shift, .option, .control]) == .command,
           let key = event.charactersIgnoringModifiers, let section = Int(key),
           selectSection?(section - 1) == true {
            return true
        }
        return super.performKeyEquivalent(with: event)
    }
}

/// The toolbar's style menu: the bibliography and finished copy use this style.
private struct HomeStyleChoice: View {
    @ObservedObject var store: HomeStore

    var body: some View {
        if let words = store.model?.words {
            CitationFormatChoice(label: words.citationStyle, prompt: words.searchStyles,
                                 defaultLabel: words.defaultStyle, selection: $store.style,
                                 search: store.citationStyles, compact: true)
        } else {
            // Holds the item's place, so the toolbar measures it before the words arrive.
            ProgressView().controlSize(.small)
        }
    }
}

/// The Ibis window: the sidebar, the selected document or list, and the
/// toolbar. The window title names what is shown, once; the subtitle says
/// how it stands.
private struct HomeRoot: View {
    @ObservedObject var store: HomeStore
    let additions: AiAdditionsObserver

    var body: some View {
        NavigationSplitView {
            HomeSidebar(store: store, additions: additions)
                .id(library)
                .navigationSplitViewColumnWidth(min: MacLayout.homeSidebarWidth.lowerBound,
                                                ideal: MacLayout.homeSidebarWidth.lowerBound,
                                                max: MacLayout.homeSidebarWidth.upperBound)
        } detail: {
            HomeContent(store: store)
                .id(library)
                .navigationTitle(title)
                .navigationSubtitle(subtitle)
        }
        .toolbar { toolbar }
    }

    /// Another library's views start anew: nothing typed, chosen or open in the last one stays.
    private var library: ObjectIdentifier { ObjectIdentifier(store) }

    private var title: String {
        if store.section == .thisDocument {
            return store.document?.name ?? PickerWords.text(.app)
        }
        return store.model?.sections.first { $0.section == store.section }?.title ?? PickerWords.text(.app)
    }

    private var subtitle: String {
        if store.section == .library { return store.library?.matches ?? "" }
        guard store.section == .thisDocument, store.document != nil else { return "" }
        return store.reports[.thisDocument]?.message ?? ""
    }

    /// The style menu, Refresh, Share and Copy Bibliography, with the open
    /// document's own actions beside them.
    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        if !store.shownItems.isEmpty {
            ToolbarItem(placement: .primaryAction) { HomeStyleChoice(store: store).id(library).disabled(store.busy) }
        }
        // The style stands in its own glass; the actions on the shown list share one.
        ToolbarSpacer(.fixed, placement: .primaryAction)
        if let words = store.model?.words {
            ToolbarItemGroup(placement: .primaryAction) {
                if store.section == .thisDocument, let document = store.document {
                    if let action = document.checkAction {
                        HomeActionButton(store: store, action: action, symbol: "arrow.clockwise")
                    }
                } else {
                    Button(words.refresh, systemImage: "arrow.clockwise", action: store.refresh)
                        .help(words.refresh)
                        .disabled(store.busy)
                }
                if store.section != .thisDocument || store.reports[.thisDocument]?.tools?.pack != nil {
                    Button(words.share, systemImage: "square.and.arrow.up", action: store.shareShown)
                        .help(words.share)
                        .disabled(store.busy || (store.section == .library && (store.chosen.isEmpty || store.library?.query.trash == true)))
                }
                Button(words.copyBibliography, systemImage: "document.on.document", action: store.copyBibliography)
                    .help(words.copyBibliography)
                    .disabled(store.bibliography == nil)
                if store.section == .thisDocument, let document = store.document {
                    Menu {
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
                    } label: {
                        Label(PickerWords.text(.actionsTitle), systemImage: "ellipsis.circle")
                    }
                    .help(PickerWords.text(.actionsTitle))
                    .disabled(store.busy)
                }
            }
        }
    }
}
