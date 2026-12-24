import AppKit
import SwiftUI

@MainActor
final class HomeWindow: NSWindowController, NSWindowDelegate {
    private(set) var store: HomeStore
    private let additions: AiAdditionsObserver
    private let closed: () -> Void

    init(store: HomeStore, additions: AiAdditions?, closed: @escaping () -> Void) {
        let observed = AiAdditionsObserver(additions)
        self.store = store
        self.additions = observed
        self.closed = closed
        store.aiAdditions = additions
        let window = Self.window(showing: store, additions: observed)
        window.setContentSize(MacLayout.homeSize)
        super.init(window: window)
        window.center()
        adopt(window)
    }

    required init?(coder: NSCoder) { nil }

    private static func window(showing store: HomeStore, additions: AiAdditionsObserver) -> HomeKeyWindow {
        let content = NSHostingController(rootView: HomeRoot(store: store, additions: additions))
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

        let new = Self.window(showing: next, additions: additions)
        let fullScreen = old.styleMask.contains(.fullScreen)
        if fullScreen { new.center() } else { new.setFrame(old.frame, display: false) }
        adopt(new)
        window = new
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
                .navigationSplitViewColumnWidth(min: MacLayout.homeSidebarWidth.lowerBound,
                                                ideal: MacLayout.homeSidebarWidth.lowerBound,
                                                max: MacLayout.homeSidebarWidth.upperBound)
        } detail: {
            HomeContent(store: store)
                .navigationTitle(title)
                .navigationSubtitle(subtitle)
        }
        .toolbar { toolbar }
    }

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
            ToolbarItem(placement: .primaryAction) { HomeStyleChoice(store: store).disabled(store.busy) }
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
