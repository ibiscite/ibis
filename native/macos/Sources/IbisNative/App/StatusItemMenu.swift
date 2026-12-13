import AppKit

/// Presents confirmed app state in a native menu. The app owns source changes and
/// permission requests, including rechecking a source when an action is chosen.
@MainActor
final class StatusItemMenu: NSObject, NSMenuDelegate {
    enum Recovery: Equatable {
        case choose
        case locate(name: String, file: URL)

        func title(in language: Language) -> String {
            switch self {
            case .choose: PickerWords.text(.choose, in: language)
            case let .locate(name, _): PickerWords.text(.findLibrary, name, in: language)
            }
        }
    }

    enum Action: Equatable {
        case open
        case searchFromScreen
        case addReference
        case openHome
        case openPreview
        case recentPreview(UUID)
        case verifyCitations
        case reviewAiAdditions
        case resetPosition
        case shortcuts
        case openLibrary(LibrarySelection)
        case openSource
        case reloadLibrary
        case recover(Recovery)
        case copyRecent(Fingerprint, bibliography: Bool)
        case undoProjectAppend
        case allowPaste
        case pausePaste(Bool)
        case pauseAi(Bool)
        case settings
        case about
        /// An item of the Help submenu, declared by the engine for every system.
        case help(HelpItem)
        /// The updater's item, with the action its title named when the menu showed it.
        case update(SettingsAction?)
        case quit
    }

    var recentPreviews: [(id: UUID, title: String)] = []

    enum Library {
        case unconfirmed
        case none
        case source(name: String, selection: LibrarySelection?)
        case unavailable(problem: String, recovery: Recovery)

        init(saved: SettingsLibrary?) {
            guard let saved else {
                self = .none
                return
            }
            guard saved.missing else {
                self = .source(name: saved.name, selection: nil)
                return
            }
            self = .unavailable(problem: PickerWords.text(.libraryMissing, saved.name),
                                recovery: Self.locate(name: saved.name, file: saved.file))
        }

        init(opened: PickerOpenResult, selection: LibrarySelection?) {
            guard let library = opened.libraries.first else {
                self = .none
                return
            }
            if library.condition == .ready {
                let matchingSelection = selection.flatMap { $0.file?.path == library.file ? $0 : nil }
                self = .source(name: library.name, selection: matchingSelection)
                return
            }
            let status = opened.status.first { $0.kind == .library }
            let recovery: Recovery = switch status?.fix {
            case .locateLibrary: Self.locate(name: library.name, file: library.file)
            case .chooseLibrary: .choose
            default: library.condition == .missing ? Self.locate(name: library.name, file: library.file) : .choose
            }
            let fallback = library.condition == .missing
                ? PickerWords.text(.libraryMissing, library.name) : PickerWords.text(.requestFailed)
            self = .unavailable(problem: status?.text ?? fallback, recovery: recovery)
        }

        var summary: String? { summary(in: PickerWords.language) }

        func summary(in language: Language) -> String? {
            switch self {
            case .unconfirmed: nil
            case .none: PickerWords.text(.noLibrarySelected, in: language)
            case let .source(name, _): name
            case let .unavailable(problem, _): problem
            }
        }

        private static func locate(name: String, file: String?) -> Recovery {
            guard let file else { return .choose }
            return .locate(name: name, file: URL(fileURLWithPath: file))
        }
    }

    struct Snapshot {
        let shortcut: OpeningShortcut?
        let shortcutIssue: PickerWord?
        let secureInput: Bool
        let library: Library
        let pasteEnabled: Bool
        let pasteGranted: Bool
        var aiPaused = false
        var aiConnected = false
        var monochrome = false
        var lastAiRequest: Date?
        var pdfIndexStatus: String?
        var recent: [PickerRecentCitation] = []
        /// "Newer settings from your Windows PC" while another computer's settings wait in the backup folder.
        var newerSettings: String?
    }

    /// State from settings and picker operations the app already performs.
    @MainActor struct State {
        let libraries: LibrarySources
        private var confirmedPaste: Bool?
        private(set) var aiPaused = false
        private(set) var monochrome = false
        private(set) var recent: [PickerRecentCitation] = []
        private(set) var newerSettings: String?

        init(libraries: LibrarySources? = nil) { self.libraries = libraries ?? LibrarySources() }

        var pasteEnabled: Bool { confirmedPaste ?? false }

        mutating func seed(from saved: SettingsResult) {
            if !libraries.hasSavedSnapshot, libraries.opened == nil { libraries.read(saved.libraries.first) }
            if confirmedPaste == nil { confirmedPaste = saved.preferences.paste }
            aiPaused = saved.pauseAi
            monochrome = saved.preferences.monochromeMenuBar
            newerSettings = saved.backupFolder?.offer?.text
            updateRecent(saved)
        }

        mutating func opened(_ result: PickerOpenResult) {
            libraries.confirmOpening(result)
            confirmedPaste = result.pasteEnabled
        }

        mutating func appliedSettings(_ saved: SettingsResult) {
            confirmedPaste = saved.preferences.paste
            aiPaused = saved.pauseAi
            monochrome = saved.preferences.monochromeMenuBar
            newerSettings = saved.backupFolder?.offer?.text
            updateRecent(saved)
        }

        mutating func updateRecent(_ saved: SettingsResult) {
            recent = saved.recentPickerCitations ?? []
        }

        mutating func confirmAiPause(_ paused: Bool) { aiPaused = paused }

        func library(selection: LibrarySelection?) -> Library {
            if let opened = libraries.opened { return Library(opened: opened, selection: selection) }
            if libraries.hasSavedSnapshot { return Library(saved: libraries.saved) }
            return .unconfirmed
        }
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
        button?.setAccessibilityTitle([name, state.library.summary(in: language), pending].compactMap { $0 }.joined(separator: ", "))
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
            for citation in state.recent {
                add(citation.label, action: .copyRecent(citation.id, bibliography: false))
                let alternate = add(word(.recentBibliographyEntry, citation.label),
                                    action: .copyRecent(citation.id, bibliography: true), modifiers: .option)
                alternate.isAlternate = true
            }
        case .library:
            if case let .unavailable(problem, recovery) = state.library {
                summary(problem)
                add(recovery.title(in: language), action: .recover(recovery))
            } else if let text = state.library.summary(in: language) {
                // The status line opens the library's own actions.
                let line = NSMenuItem(title: text, action: nil, keyEquivalent: "")
                let actions = NSMenu()
                if case let .source(name, selection) = state.library {
                    let target = selection?.file?.lastPathComponent ?? name
                    add(word(.openLibraryFile, target), action: selection.map(Action.openLibrary) ?? .openSource,
                        to: actions)
                    add(word(.reload), action: .reloadLibrary, key: "r", modifiers: .command, to: actions)
                    add(word(.switchLibrary), action: .recover(.choose), to: actions)
                } else {
                    add(Recovery.choose.title(in: language), action: .recover(.choose), to: actions)
                }
                actions.addItem(.separator())
                add(word(.verifyCitations), action: .verifyCitations, to: actions)
                line.submenu = actions
                menu.addItem(line)
            }
        case .reviewAiAdditions:
            guard let pending else { return }
            summary(pending)
            add(word(.reviewAdditions), action: .reviewAiAdditions)
        case .undoProjectAppend:
            if let projectAppend { add(projectAppend.title, action: .undoProjectAppend) }
        case .pasteAccess:
            if state.pasteEnabled && !state.pasteGranted { add(word(.allowPaste), action: .allowPaste) }
            // Pasting is on by default; one click pauses it, and the same place resumes it.
            add(SettingsDeclaration.text(state.pasteEnabled ? "settings-pause-paste" : "settings-resume-paste", in: language),
                action: .pausePaste(state.pasteEnabled))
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

    private func summary(_ title: String) {
        let item = NSMenuItem(title: title, action: nil, keyEquivalent: "")
        item.isEnabled = false
        menu.addItem(item)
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
        case let .openLibrary(expected):
            guard case let .source(_, selection) = snapshot().library, selection == expected else { return }
        case .reloadLibrary:
            guard case .source = snapshot().library else { return }
        case let .recover(expected):
            if case .locate = expected {
                guard case let .unavailable(_, recovery) = snapshot().library, recovery == expected else { return }
            }
        case let .copyRecent(id, bibliography):
            guard snapshot().recent.contains(where: { $0.id == id }) else { return }
            perform(.copyRecent(id, bibliography: bibliography || NSEvent.modifierFlags.contains(.option)))
            return
        default: break
        }
        perform(action)
    }
}
