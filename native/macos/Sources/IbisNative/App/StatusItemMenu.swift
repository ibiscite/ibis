import AppKit

/// Presents confirmed app state in a native menu. The app owns source changes and
/// permission requests, including rechecking a source when an action is chosen.
@MainActor
final class StatusItemMenu: NSObject, NSMenuDelegate {
    enum Recovery: Equatable {
        case choose
        case locate(name: String, file: URL)

        var title: String {
            switch self {
            case .choose: PickerWords.text(.choose)
            case let .locate(name, _): PickerWords.text(.findLibrary, name)
            }
        }
    }

    enum Action: Equatable {
        case open
        case resetPosition
        case shortcuts
        case openLibrary(LibrarySelection)
        case recover(Recovery)
        case allowPaste
        case pauseAi(Bool)
        case settings
        case about
        /// The updater's item, with the action its title named when the menu showed it.
        case update(SettingsAction?)
        case quit
    }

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
                let matchingSelection = selection.flatMap { $0.file.path == library.file ? $0 : nil }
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

        var summary: String? {
            switch self {
            case .unconfirmed: nil
            case .none: PickerWords.text(.noLibrarySelected)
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
    }

    /// State from settings and picker operations the app already performs.
    @MainActor struct State {
        let libraries: LibrarySources
        private var confirmedPaste: Bool?
        private(set) var aiPaused = false

        init(libraries: LibrarySources? = nil) { self.libraries = libraries ?? LibrarySources() }

        var pasteEnabled: Bool { confirmedPaste ?? false }

        mutating func seed(from saved: SettingsResult) {
            if !libraries.hasSavedSnapshot, libraries.opened == nil { libraries.read(saved.libraries.first) }
            if confirmedPaste == nil { confirmedPaste = saved.preferences.paste }
            aiPaused = saved.pauseAi
        }

        mutating func opened(_ result: PickerOpenResult) {
            libraries.confirmOpening(result)
            confirmedPaste = result.pasteEnabled
        }

        mutating func appliedSettings(_ saved: SettingsResult) {
            confirmedPaste = saved.preferences.paste
            aiPaused = saved.pauseAi
        }

        func library(selection: LibrarySelection?) -> Library {
            if let opened = libraries.opened { return Library(opened: opened, selection: selection) }
            if libraries.hasSavedSnapshot { return Library(saved: libraries.saved) }
            return .unconfirmed
        }
    }

    let menu = NSMenu()
    private let snapshot: () -> Snapshot
    private let updateEntry: () -> UpdateStatus.MenuEntry?
    private let perform: (Action) -> Void
    private weak var button: NSStatusBarButton?
    private var tracking = false

    init(snapshot: @escaping () -> Snapshot, updateEntry: @escaping () -> UpdateStatus.MenuEntry? = { nil },
         perform: @escaping (Action) -> Void) {
        self.snapshot = snapshot
        self.updateEntry = updateEntry
        self.perform = perform
        super.init()
        menu.autoenablesItems = false
        menu.delegate = self
    }

    func attach(to statusItem: NSStatusItem) {
        button = statusItem.button
        update()
        statusItem.menu = menu
    }

    func menuWillOpen(_ menu: NSMenu) {
        update()
        tracking = true
    }

    func menuDidClose(_ menu: NSMenu) { tracking = false }

    func update() {
        let state = snapshot()
        let name = PickerWords.text(.app)
        button?.setAccessibilityTitle(state.library.summary.map { "\(name), \($0)" } ?? name)
        guard !tracking else { return }
        menu.removeAllItems()

        let open = PickerWords.text(.open)
        if let shortcut = state.shortcut {
            let key = shortcut.menuKey
            add(key.isEmpty ? "\(open) (\(shortcut.label))" : open, action: .open,
                key: key, modifiers: shortcut.modifiers)
        } else {
            add(open, action: .open)
        }
        let issue = state.shortcutIssue ?? (state.shortcut == nil ? .missingShortcut : nil)
        if state.secureInput { summary(PickerWords.text(.secureInputShortcut)) }
        else if let issue { summary(PickerWords.text(issue)) }
        if issue != nil { add(PickerWords.text(.shortcuts) + "…", action: .shortcuts) }
        add(PickerWords.text(.resetPosition), action: .resetPosition)

        menu.addItem(.separator())
        menu.addItem(.sectionHeader(title: PickerWords.text(.library)))
        if let text = state.library.summary { summary(text) }
        if case let .unavailable(_, recovery) = state.library {
            add(recovery.title, action: .recover(recovery))
        } else {
            if case let .source(_, selection?) = state.library {
                add(PickerWords.text(.openLibrary), action: .openLibrary(selection))
            }
            add(Recovery.choose.title, action: .recover(.choose))
        }

        menu.addItem(.separator())
        if state.pasteEnabled, !state.pasteGranted { add(PickerWords.text(.allowPaste), action: .allowPaste) }
        add(SettingsDeclaration.text(state.aiPaused ? "settings-resume-ai" : "settings-pause-ai"),
            action: .pauseAi(!state.aiPaused))
        add(PickerWords.text(.settings), action: .settings, key: ",", modifiers: .command)
        if let entry = updateEntry() { add(entry.title, action: .update(entry.action)).isEnabled = entry.isEnabled }
        add(PickerWords.text(.about), action: .about)
        menu.addItem(.separator())
        add(PickerWords.text(.quit), action: .quit, key: "q", modifiers: .command)
    }

    private func summary(_ title: String) {
        let item = NSMenuItem(title: title, action: nil, keyEquivalent: "")
        item.isEnabled = false
        menu.addItem(item)
    }

    @discardableResult
    private func add(_ title: String, action: Action, key: String = "", modifiers: NSEvent.ModifierFlags = []) -> NSMenuItem {
        let item = NSMenuItem(title: title, action: #selector(activate(_:)), keyEquivalent: key)
        item.keyEquivalentModifierMask = modifiers
        item.representedObject = action
        item.target = self
        menu.addItem(item)
        return item
    }

    @objc private func activate(_ item: NSMenuItem) {
        guard let action = item.representedObject as? Action else { return }
        switch action {
        case let .openLibrary(expected):
            guard case let .source(_, selection) = snapshot().library, selection == expected else { return }
        case let .recover(expected):
            if case .locate = expected {
                guard case let .unavailable(_, recovery) = snapshot().library, recovery == expected else { return }
            }
        default: break
        }
        perform(action)
    }
}
