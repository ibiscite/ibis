import AppKit

/// Presents confirmed app state in a native menu. The app owns source changes and
/// permission requests, including rechecking a source when an action is chosen.
@MainActor
final class StatusItemMenu: NSObject, NSMenuDelegate {
    enum Action: Equatable {
        case open
        case searchFromScreen
        case addReference
        case openHome
        case openPreview
        case openQuote(UUID)
        case recentPreview(UUID)
        case verifyCitations
        case reviewAiAdditions
        case shortcuts
        case library(TrayLibraryCommand, TrayLibrary)
        case copyRecent(RecentAction)
        case undoProjectAppend(ProjectAppendUndo)
        case decideProject(ProjectDecideRequest)
        case allowPaste
        case pausePaste(Bool)
        case pauseAi(Bool)
        case settings
        /// An item of the Help submenu, declared by the engine for every system.
        case help(HelpItem)
        /// The updater's item, with the action its title named when the menu showed it.
        case update(SettingsAction?)
        case quit
    }

    private weak var quoteItem: NSMenuItem?
    var quoteAction: QuoteOffers.Action? {
        didSet {
            if tracking { quoteItem?.isEnabled = false }
            update()
        }
    }
    var recentPreviews: [(id: UUID, title: String)] = []

    struct Snapshot {
        let shortcut: OpeningShortcut?
        let shortcutIssue: PickerWord?
        let secureInput: Bool
        let library: TrayLibrary?
        let paste: TrayPaste?
        let pasteGranted: Bool
        var aiPaused = false
        var aiConnected = false
        var monochrome = false
        var lastAiRequest: Date?
        var pdfIndexStatus: String?
        var recent: [RecentCopy] = []
        /// "Newer settings from your Windows PC" while another computer's settings wait in the backup folder.
        var newerSettings: String?
    }

    /// State from settings and picker operations the app already performs.
    @MainActor struct State {
        let libraries: LibrarySources
        private(set) var paste: TrayPaste?
        private(set) var aiPaused = false
        private(set) var monochrome = false
        private(set) var recent: [RecentCopy] = []
        private(set) var newerSettings: String?

        init(libraries: LibrarySources? = nil) { self.libraries = libraries ?? LibrarySources() }

        mutating func seed(from saved: SettingsResult) {
            if library == nil { libraries.read(saved) }
            if paste == nil { paste = saved.trayPaste }
            aiPaused = saved.pauseAi
            monochrome = saved.preferences.monochromeMenuBar
            newerSettings = saved.backupFolder?.offer?.text
            updateRecent(saved)
        }

        mutating func opened(_ result: PickerOpenResult) {
            libraries.confirmOpening(result)
            paste = result.trayPaste
        }

        mutating func appliedSettings(_ saved: SettingsResult) {
            paste = saved.trayPaste
            aiPaused = saved.pauseAi
            monochrome = saved.preferences.monochromeMenuBar
            newerSettings = saved.backupFolder?.offer?.text
            updateRecent(saved)
        }

        mutating func updateRecent(_ saved: SettingsResult) {
            recent = saved.recentCopies ?? []
        }

        mutating func confirmAiPause(_ paused: Bool) { aiPaused = paused }

        var library: TrayLibrary? { libraries.opened?.trayLibrary ?? libraries.savedTray }
    }

    let menu = NSMenu()
    private var additionCount = 0
    private var additionLabel: String?

    func updateAiAdditions(label: String, count: Int) {
        additionCount = count
        additionLabel = count > 0 ? label : nil
        update()
    }
    var projectAppend: ProjectAppendUndo? {
        didSet { update() }
    }
    /// Cited references that are not in their project's bibliography.
    var projectReferences: [ProjectOpenReference] = [] {
        didSet { update() }
    }
    private let language: Language
    private let snapshot: () -> Snapshot
    private let updateEntry: () -> UpdateStatus.MenuEntry?
    private let perform: (Action) -> Void
    private weak var button: NSStatusBarButton?
    private var tracking = false
    private var birdMotion: Task<Void, Never>?
    private var monochrome = false
    private var marks: [String: NSImage] { monochrome ? templateMarks : colourMarks }
    private lazy var templateMarks = Self.marks { suffix in
        guard let image = Self.mark("ibis-menu-bar\(suffix)") else { return nil }
        image.isTemplate = true
        return image
    }
    /// The bird in colour, drawn in the mark's light or dark gradient to suit the menu bar behind it.
    private lazy var colourMarks = Self.marks { suffix in
        guard let light = Self.mark("ibis-menu-bar-colour\(suffix)"),
              let dark = Self.mark("ibis-menu-bar-colour-on-dark\(suffix)") else { return nil }
        return NSImage(size: Self.markSize, flipped: false) { rect in
            let isDark = NSAppearance.currentDrawing().bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
            (isDark ? dark : light).draw(in: rect)
            return true
        }
    }
    private static let markSize = NSSize(width: 18, height: 18)

    private static func marks(_ make: (String) -> NSImage?) -> [String: NSImage] {
        Dictionary(uniqueKeysWithValues: ["", "-raised", "-dip-1", "-dip-2"].compactMap { suffix in
            make(suffix).map { (suffix, $0) }
        })
    }

    private static func mark(_ name: String) -> NSImage? {
        guard let file = Bundle.main.url(forResource: name, withExtension: "png"),
              let image = NSImage(contentsOf: file) else { return nil }
        image.size = markSize
        return image
    }

    init(language: Language = PickerWords.language, snapshot: @escaping () -> Snapshot,
         updateEntry: @escaping () -> UpdateStatus.MenuEntry? = { nil },
         perform: @escaping (Action) -> Void) {
        self.language = language
        self.snapshot = snapshot
        self.updateEntry = updateEntry
        self.perform = perform
        super.init()
        menu.autoenablesItems = false
        menu.delegate = self
    }

    func attach(to statusItem: NSStatusItem) {
        button = statusItem.button
        button?.image = marks[""]
        update()
        statusItem.menu = menu
    }

    func dip() { animateBird(["-dip-1", "-dip-2", "-dip-1"]) }

    func lookUp() { animateBird(["-raised", "-raised"]) }

    private func animateBird(_ frames: [String]) {
        guard !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion, marks[""] != nil else { return }
        birdMotion?.cancel()
        birdMotion = Task { [weak self] in
            for frame in frames {
                guard !Task.isCancelled, let self else { return }
                if NSWorkspace.shared.accessibilityDisplayShouldReduceMotion { break }
                if let image = marks[frame] { button?.image = image }
                try? await Task.sleep(for: .milliseconds(85))
            }
            guard !Task.isCancelled, let self else { return }
            button?.image = marks[""]
        }
    }

    func menuWillOpen(_ menu: NSMenu) {
        update()
        tracking = true
    }

    func menuDidClose(_ menu: NSMenu) { tracking = false }

    func update() {
        let state = snapshot()
        if monochrome != state.monochrome {
            monochrome = state.monochrome
            button?.image = marks[""]
        }
        let name = word(.app)
        let pending = additionLabel
        button?.setAccessibilityTitle([name, state.library?.summary, pending, quoteAction?.label].compactMap { $0 }.joined(separator: ", "))
        if let button {
            let count = additionCount
            let badge = count > 0 ? String(count) : ""
            button.title = button.image == nil ? [name, badge].filter { !$0.isEmpty }.joined(separator: " ") : badge
            button.imagePosition = .imageLeading
        }
        guard !tracking else { return }
        menu.removeAllItems()

        // The menu as the engine declares it for every system: each place in its order, with a
        // separator before each group that shows anything.
        var groupStart = false
        for item in SettingsDeclaration.statusMenu {
            groupStart = groupStart || item.groupStart
            let before = menu.items.count
            if groupStart, before > 0, menu.items.last?.isSeparatorItem == false { menu.addItem(.separator()) }
            let start = menu.items.count
            place(item.command, state: state, pending: pending)
            if menu.items.count > start {
                groupStart = false
            } else if start > before {
                menu.removeItem(at: before)
            }
        }
    }

    /// What one declared place shows now; nothing when it has nothing to offer.
    private func place(_ command: StatusCommand, state: Snapshot, pending: String?) {
        switch command {
        case .open:
            // Cite…, with its key; a shortcut problem says so and offers Shortcuts.
            let cite = word(.cite)
            if let shortcut = state.shortcut {
                let key = shortcut.menuKey
                add(key.isEmpty ? "\(cite) (\(shortcut.label))" : cite, action: .open,
                    key: key, modifiers: shortcut.modifiers)
            } else {
                add(cite, action: .open)
            }
            let issue = state.shortcutIssue ?? (state.shortcut == nil ? .missingShortcut : nil)
            if state.secureInput { summary(word(.secureInputShortcut)) }
            else if let issue { summary(word(issue)) }
            if issue != nil { add(word(.shortcuts) + "…", action: .shortcuts) }
        case .searchFromScreen:
            add(word(.searchFromScreen), action: .searchFromScreen)
        case .ibisWindow:
            add(word(.openIbisWindow), action: .openHome)
        case .openPreview:
            if let quoteAction { quoteItem = add(quoteAction.label, action: .openQuote(quoteAction.id)) }
            if recentPreviews.isEmpty {
                add(word(.previewOpen), action: .openPreview)
            } else {
                let list = NSMenu()
                add(word(.previewChooseFile), action: .openPreview, to: list)
                list.addItem(.separator())
                for preview in recentPreviews {
                    add(preview.title, action: .recentPreview(preview.id), to: list)
                }
                let group = NSMenuItem(title: word(.previewRecent), action: nil, keyEquivalent: "")
                group.submenu = list
                menu.addItem(group)
            }
        case .addReference:
            add(word(.addReferenceMenu), action: .addReference, key: "n", modifiers: .command)
        case .recentCitations:
            guard !state.recent.isEmpty else { return }
            menu.addItem(.sectionHeader(title: word(.recentPickerCitations)))
            for copy in state.recent {
                let item = add(copy.label, action: .copyRecent(copy.action),
                               modifiers: copy.action.bibliography ? .option : [])
                item.isAlternate = copy.action.bibliography
            }
        case .library:
            guard let library = state.library else { return }
            let line = NSMenuItem(title: library.summary, action: nil, keyEquivalent: "")
            let actions = NSMenu()
            for item in library.actions {
                let reload = item.command == .reload
                add(item.label, action: .library(item.command, library), key: reload ? "r" : "",
                    modifiers: reload ? .command : [], to: actions)
            }
            actions.addItem(.separator())
            add(word(.verifyCitations), action: .verifyCitations, to: actions)
            line.submenu = actions
            menu.addItem(line)
        case .reviewAiAdditions:
            guard let pending else { return }
            summary(pending)
            add(word(.reviewAdditions), action: .reviewAiAdditions)
        case .undoProjectAppend:
            if let projectAppend { add(projectAppend.title, action: .undoProjectAppend(projectAppend)) }
        case .openProjectReferences:
            for open in projectReferences {
                let choices = NSMenu()
                summary(open.text, to: choices)
                for choice in open.actions {
                    add(choice.label, action: .decideProject(.init(decision: choice.decision, id: open.id)), to: choices)
                }
                let item = NSMenuItem(title: open.title, action: nil, keyEquivalent: "")
                item.submenu = choices
                menu.addItem(item)
            }
        case .pasteAccess:
            guard let paste = state.paste else { return }
            if !state.pasteGranted, let label = paste.allow { add(label, action: .allowPaste) }
            add(paste.label, action: .pausePaste(paste.enabled))
        case .aiAccess:
            let showAiControl = state.aiConnected || state.aiPaused
            if showAiControl {
                add(SettingsDeclaration.text(state.aiPaused ? "settings-resume-ai" : "settings-pause-ai", in: language),
                    action: .pauseAi(!state.aiPaused))
            }
            if let lastRequest = state.aiPaused ? nil : state.lastAiRequest {
                let formatter = RelativeDateTimeFormatter()
                formatter.locale = PickerWords.interfaceLocale(language, region: Locale.current.region)
                let time = formatter.localizedString(for: lastRequest, relativeTo: Date())
                summary(word(.lastAiRequest, time))
            }
            if let status = state.pdfIndexStatus {
                for line in status.split(separator: "\n") { summary(String(line)) }
            }
        case .settings:
            // Another computer's settings wait in the backup folder: Settings shows them for review.
            if let newer = state.newerSettings { add(newer + "…", action: .settings) }
            add(word(.appTraySettings), action: .settings, key: ",", modifiers: .command)
        case .update:
            if let entry = updateEntry(), entry.action == .restartToUpdate {
                add(entry.title, action: .update(entry.action)).isEnabled = entry.isEnabled
            }
        case .help:
            let help = NSMenu(title: word(.helpMenu))
            for item in SettingsDeclaration.help {
                if item.groupStart, !help.items.isEmpty { help.addItem(.separator()) }
                add(SettingsDeclaration.text(item.label, in: language), action: .help(item), to: help)
            }
            let helpItem = NSMenuItem(title: word(.helpMenu), action: nil, keyEquivalent: "")
            helpItem.submenu = help
            menu.addItem(helpItem)
        case .quit:
            add(word(.quit), action: .quit, key: "q", modifiers: .command)
        }
    }

    private func word(_ key: PickerWord, _ value: String? = nil) -> String {
        PickerWords.text(key, value, in: language)
    }

    private func summary(_ title: String, to target: NSMenu? = nil) {
        let item = NSMenuItem(title: title, action: nil, keyEquivalent: "")
        item.isEnabled = false
        (target ?? menu).addItem(item)
    }

    @discardableResult
    private func add(_ title: String, action: Action, key: String = "", modifiers: NSEvent.ModifierFlags = [],
                     to target: NSMenu? = nil) -> NSMenuItem {
        let item = NSMenuItem(title: title, action: #selector(activate(_:)), keyEquivalent: key)
        item.keyEquivalentModifierMask = modifiers
        item.representedObject = action
        item.target = self
        (target ?? menu).addItem(item)
        return item
    }

    @objc private func activate(_ item: NSMenuItem) {
        guard let action = item.representedObject as? Action else { return }
        switch action {
        case let .openQuote(id):
            guard quoteAction?.id == id else { return }
        case let .library(_, expected):
            guard snapshot().library == expected else { return }
        case let .undoProjectAppend(append):
            guard projectAppend == append else { return }
        case let .copyRecent(copy):
            guard snapshot().recent.contains(where: { $0.action == copy }) else { return }
        default: break
        }
        perform(action)
    }
}
