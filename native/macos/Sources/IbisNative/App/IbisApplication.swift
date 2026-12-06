import AppKit
import CIbisNative
import Carbon
import Combine
import SwiftUI
import UniformTypeIdentifiers

@main
struct IbisApplication {
    @MainActor
    static func main() {
        let application = NSApplication.shared
        let delegate = PickerApp()
        application.delegate = delegate
        application.setActivationPolicy(.accessory)
        withExtendedLifetime(delegate) { application.run() }
    }
}

@MainActor
private final class PickerApp: NSObject, NSApplicationDelegate, NSMenuItemValidation {
    private struct Launch {
        let file: URL?
        let show: Bool
        let appearance: NSAppearance.Name?

        init() {
            let arguments = CommandLine.arguments
            show = arguments.contains("--show")
            file = arguments.firstIndex(of: "--file").flatMap { index in
                guard arguments.indices.contains(index + 1) else { return nil }
                return URL(fileURLWithPath: arguments[index + 1]).standardizedFileURL
            }
            appearance = arguments.firstIndex(of: "--appearance").flatMap { index in
                guard arguments.indices.contains(index + 1) else { return nil }
                return arguments[index + 1] == "dark" ? .darkAqua : .aqua
            }
        }
    }

    private let launch = Launch()
    private let engineBinary = Bundle.main.bundleURL.appendingPathComponent("Contents/MacOS/ibis")
    private lazy var engine = EngineClient(binary: engineBinary)
    private lazy var loginItem = LoginItem()
    private lazy var store = PickerStore(engine: engine, file: launch.file, loginOffer: LoginOffer(loginItem: loginItem),
                                         openPicker: ReviewState.pickerOpen(using: engine))
    private lazy var panel: PickerPanel = {
        let panel = PickerPanel(store: store, chooseLibrary: { [weak self] missing in
            self?.chooseLibrary(missing: missing, fromPicker: true)
        }, useLibrary: { [weak self] file in
            guard let self, !self.panel.choosingLibrary, !self.store.isDelivering else { return }
            self.useLibrary(.file(file), fromSettings: false)
        }, defaults: UserDefaults.standard)
        panel.openSettings = { [weak self] in self?.showSettings() }
        panel.openLibrary = { [weak self] in self?.showLibrary() }
        store.needsPasteAccess = { PermissionHelper.shared.showAtPaste() }
        store.didDeliver = { [weak self] in self?.nod() }
        store.didReceiveDelivery = { NoticeHUD.shared.show($0) }
        store.didSaveSettings = { [weak self] saved in
            guard let self else { return }
            settingsWindow?.didSave(saved)
            menuState.appliedSettings(saved)
            statusMenu.update()
        }
        store.performNoticeOffer = { [weak self] prompt in
            if prompt == .restartToUpdate { self?.restartFromNotice() }
        }
        return panel
    }()
    private var settingsWindow: NativeSettingsWindow?
    private lazy var editorRequests = EditorRequests(engine: engine.separateConnection(), open: { [weak self] request in
        guard let self, !updates.restarting else { return false }
        return panel.summonForEditor(request)
    }, ended: { [weak self] request in self?.panel.editorRequestEnded(request) })

    private var settings: NativeSettingsWindow {
        if let settingsWindow { return settingsWindow }
        let window = NativeSettingsWindow(
            engine: engine, shortcuts: shortcuts, loginItem: loginItem,
            libraries: libraries,
            chooseLibrary: { [weak self] window, missing in self?.chooseLibrary(missing: missing, in: window) },
            reloadLibrary: { [weak self] in self?.store.reload() },
            updates: updates.status ?? ReviewState.requested?.updateStatus,
            applied: { [weak self] saved in
                guard let self else { return }
                store.applySettings(saved)
                menuState.appliedSettings(saved)
                statusMenu.update()
            }
        )
        settingsWindow = window
        return window
    }
    private var welcomeWindow: WelcomeWindow?
    private var aboutWindow: NSWindowController?
    private var shortcutCard: ShortcutCard?
    /// Accepted toggles, so a launch still reading settings yields to one.
    private var toggleCount = 0

    private var welcome: WelcomeWindow {
        if let welcomeWindow { return welcomeWindow }
        let window = WelcomeWindow(
            engine: engine, shortcuts: shortcuts, loginItem: loginItem, libraries: libraries,
            updates: updates.status ?? ReviewState.requested?.updateStatus,
            chooseLibrary: { [weak self] window, missing in self?.chooseLibrary(missing: missing, in: window) },
            reloadLibrary: { [weak self] in self?.store.reload() },
            openPicker: { [weak self] in
                // The welcome has closed. Once Ibis has stepped back, the picker opens over that app,
                // as the shortcut does; with another Ibis window open, Ibis stays in front.
                Task { @MainActor [weak self] in
                    let ibis = ProcessInfo.processInfo.processIdentifier
                    var waited = 0
                    while waited < 50, self?.ibisWindowOpen == false,
                          NSWorkspace.shared.frontmostApplication?.processIdentifier == ibis {
                        try? await Task.sleep(for: .milliseconds(20))
                        waited += 1
                    }
                    guard let self, !panel.pickerIsOpen else { return }
                    toggle()
                }
            },
            tryPractice: { [weak self] in
                guard let self, !updates.restarting else { return }
                panel.summonPractice()
            },
            showShortcutCard: { [weak self] in
                guard let self, !updates.restarting else { return }
                restoreAccessoryWhenPossible()
                if shortcutCard == nil { shortcutCard = ShortcutCard() }
                shortcutCard?.show(shortcuts: shortcuts) { [weak self] in
                    self?.presentWelcome(startingAt: .shortcut)
                }
            },
            applied: { [weak self] saved in
                guard let self else { return }
                store.applySettings(saved)
                menuState.appliedSettings(saved)
                statusMenu.update()
                // An open Settings shows the change too; the welcome rereads when it comes forward.
                settingsWindow?.didSave(saved)
            }
        )
        welcomeWindow = window
        return window
    }

    private lazy var updates = AppUpdates(picker: { [weak self] in
        guard let self else { return nil }
        return (panel, store)
    }, isIdle: { [weak self] in
        guard let self else { return false }
        return !shortcuts.recording && !PermissionHelper.shared.isShowing && !ibisWindowOpen
    })

    private var libraryWindow: LibraryWindow?
    private var previousApp: NSRunningApplication?
    private let status = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
    private lazy var libraries = LibrarySources(sessionFile: launch.file)
    private lazy var menuState = StatusItemMenu.State(libraries: libraries)
    private var menuCatalog: AnyCancellable?
    private lazy var statusMenu = StatusItemMenu(snapshot: { [unowned self] in
        .init(shortcut: shortcuts.active, shortcutIssue: shortcuts.registrationIssue, secureInput: PermissionHelper.shared.secureInputEnabled,
              library: menuState.library(selection: store.librarySelection), pasteEnabled: menuState.pasteEnabled,
              pasteGranted: PermissionHelper.shared.isGranted)
    }, updateEntry: { [weak self] in
        self?.updates.status?.menuEntry
    }, perform: { [weak self] action in self?.runStatusAction(action) })
    private lazy var shortcuts: OpeningShortcuts = OpeningShortcuts(engine: engine, action: { [weak self] in
        guard let self else { return }
        if shortcuts.recording { shortcuts.cancelRecording() }
        else {
            welcomeWindow?.completeShortcutTrial()
            toggle()
        }
    }, updateMenu: { [weak self] _ in self?.statusMenu.update() })
    private var layoutObserver: NSObjectProtocol?
    private var windowObserver: NSObjectProtocol?
    // AppKit may send a file-open event before the app finishes launching.
    private var launchToggleRequests: [OpeningToggle]? = []

    func applicationDidFinishLaunching(_ notification: Notification) {
        ibis_native_watch_own_copies()
        let event = NSAppleEventManager.shared().currentAppleEvent
        let afterUpdate = UpdateRelaunch.consume()
        if let path = Bundle.main.path(forResource: "ibis-menu-bar", ofType: "png"),
           let image = NSImage(contentsOfFile: path) {
            image.isTemplate = true
            image.size = NSSize(width: 18, height: 18)
            status.button?.image = image
        } else {
            status.button?.title = PickerWords.text(.app)
        }
        statusMenu.attach(to: status)
        menuCatalog = store.$catalog.sink { [weak self] catalog in
            guard let self, let catalog else { return }
            menuState.opened(catalog)
            statusMenu.update()
        }
        installAppMenu()
        windowObserver = NotificationCenter.default.addObserver(forName: NSWindow.willCloseNotification,
                                                                 object: nil, queue: .main) { [weak self] _ in
            Task { @MainActor in self?.restoreAccessoryWhenPossible() }
        }
        shortcuts.start { [weak self] saved in
            guard let self else { return }
            menuState.seed(from: saved)
            statusMenu.update()
            // macOS dropped the paste grant during the update: ask again now, not at the next paste.
            if afterUpdate?.lost == true { PermissionHelper.shared.show(ifEnabled: saved.preferences.paste) }
        }
        layoutObserver = DistributedNotificationCenter.default().addObserver(
            forName: Notification.Name(kTISNotifySelectedKeyboardInputSourceChanged as String),
            object: nil, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.shortcuts.layoutChanged() }
        }
        if let appearance = launch.appearance { NSApp.appearance = NSAppearance(named: appearance) }
        let requests = launchToggleRequests ?? []
        launchToggleRequests = nil
        if let state = ReviewState.requested {
            Task { await state.run(panel: panel, settings: settings, welcome: { [unowned self] in welcome }) }
        } else {
            open(for: .launch(event: event, pendingToggle: !requests.isEmpty,
                              afterUpdate: afterUpdate != nil, showRequested: launch.show))
        }
        requests.forEach { _ = answerToggle($0) }
        updates.status?.changed = { [weak self] in self?.updateChanged() }
        updates.start()
        WordPane.shared.start(binary: engineBinary)
        if ReviewState.requested == nil { editorRequests.start() }
    }

    /// The menus follow the updater, and a staged update offers one picker notice.
    private func updateChanged() {
        statusMenu.update()
        store.offerUpdate(updates.status?.isReady == true)
    }

    /// Restart in the picker's notice: the picker closes first, and the update
    /// applies once its dismissal settles with no citation in progress.
    private func restartFromNotice() {
        panel.dismiss()
        let dismissal = store.dismissal
        Task { [weak self] in
            await dismissal?.value
            self?.updates.status?.restartWhenFree()
        }
    }

    @objc private func checkForUpdates(_ sender: NSMenuItem) {
        updates.status?.performMenuEntry(sender.representedObject as? SettingsAction)
    }

    func validateMenuItem(_ menuItem: NSMenuItem) -> Bool {
        let isUndo = menuItem.action == #selector(undoFromEditMenu(_:))
        let isRedo = menuItem.action == #selector(redoFromEditMenu(_:))
        if isUndo || isRedo {
            if panel.isKeyWindow {
                let command: PickerActionId = isUndo ? .undo : .redo
                let binding = store.key(for: command)
                menuItem.keyEquivalent = binding?.key ?? ""
                menuItem.keyEquivalentModifierMask = binding?.modifiers ?? []
                return store.canRun(command)
            }
            menuItem.keyEquivalent = "z"
            menuItem.keyEquivalentModifierMask = isUndo ? [.command] : [.command, .shift]
            let availability = isUndo ? \UndoManager.canUndo : \UndoManager.canRedo
            return NSApp.keyWindow?.firstResponder?.undoManager?[keyPath: availability] == true
                || NSApp.keyWindow?.undoManager?[keyPath: availability] == true
        }
        if menuItem.action == #selector(copyVersion) { return AboutVersion.line() != nil }
        guard menuItem.action == #selector(checkForUpdates(_:)) else { return true }
        guard let entry = updates.status?.menuEntry else { return false }
        menuItem.title = entry.title
        menuItem.representedObject = entry.action
        return entry.isEnabled
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows: Bool) -> Bool {
        if hasVisibleWindows, settingsWindow?.window?.isMainWindow == true || welcomeWindow?.window?.isMainWindow == true {
            return true
        }
        showPicker(for: .reopen)
        return false
    }

    /// Ibis opened by itself: the Welcome window on first run, when no library is
    /// saved yet, and the picker otherwise. A library file given at launch is a library.
    private func open(for request: PickerOpening) {
        guard request.shouldShow else { return }
        guard launch.file == nil else { return showPicker(for: request) }
        let toggles = toggleCount
        Task {
            let saved = try? await engine.readSettings()
            // A toggle while the engine answered has already opened or closed Ibis.
            guard toggles == toggleCount else { return }
            if let saved, WelcomeWindow.isFirstRun(saved), !panel.pickerIsOpen { showWelcome() }
            else { showPicker(for: request) }
        }
    }

    @objc private func showWelcome() {
        presentWelcome(startingAt: nil)
    }

    private func presentWelcome(startingAt step: OnboardingStepId?) {
        guard !updates.restarting else { return }
        shortcutCard?.hide()
        activateAppWindow()
        welcome.showWindow(nil, startingAt: step)
    }

    private func showPicker(for request: PickerOpening) {
        guard request.shouldShow, !updates.restarting, !panel.pickerIsOpen else { return }
        summonPicker()
    }

    private func summonPicker() {
        shortcutCard?.hide()
        panel.summon()
    }

    func application(_ application: NSApplication, openFile filename: String) -> Bool {
        guard let receipt = OpeningToggle(file: filename) else { return false }
        if launchToggleRequests != nil {
            launchToggleRequests?.append(receipt)
            // AppKit accepts the file now. The CLI waits for the actual toggle.
            return true
        }
        return answerToggle(receipt)
    }

    private func answerToggle(_ receipt: OpeningToggle) -> Bool {
        receipt.answer(when: !updates.restarting, toggle: toggle)
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        updates.canTerminate ? .terminateNow : .terminateCancel
    }

    func applicationWillTerminate(_ notification: Notification) {
        WordPane.shared.stop()
        if ReviewState.requested == nil { editorRequests.stop() }
        if let layoutObserver { DistributedNotificationCenter.default().removeObserver(layoutObserver) }
        if let windowObserver { NotificationCenter.default.removeObserver(windowObserver) }
    }

    private func installAppMenu() {
        let menu = NSMenu()
        menu.addItem(item(PickerWords.text(.about), action: #selector(showAbout)))
        menu.addItem(item(PickerWords.text(.copyVersion), action: #selector(copyVersion)))
        if updates.status != nil { menu.addItem(item(PickerWords.text(.checkForUpdates), action: #selector(checkForUpdates(_:)))) }
        menu.addItem(.separator())
        menu.addItem(item(PickerWords.text(.settings), action: #selector(showSettings), key: ","))
        menu.addItem(.separator())
        menu.addItem(item(PickerWords.text(.quit), action: #selector(quit), key: "q"))
        let root = NSMenu()
        let application = NSMenuItem()
        application.submenu = menu
        root.addItem(application)
        // Text fields take Cut, Copy, Paste and Select All from these items; without
        // them the keys do nothing. The picker routes its own keys, such as ⌘Z, first.
        let edit = NSMenu(title: PickerWords.text(.editMenu))
        edit.addItem(item(PickerWords.text(.undo), action: #selector(undoFromEditMenu(_:)), key: "z"))
        let redo = item(PickerWords.text(.editRedo), action: #selector(redoFromEditMenu(_:)), key: "z")
        redo.keyEquivalentModifierMask = [.command, .shift]
        edit.addItem(redo)
        edit.addItem(.separator())
        edit.addItem(NSMenuItem(title: PickerWords.text(.editCut), action: #selector(NSText.cut(_:)), keyEquivalent: "x"))
        edit.addItem(NSMenuItem(title: PickerWords.text(.editCopy), action: #selector(NSText.copy(_:)), keyEquivalent: "c"))
        edit.addItem(NSMenuItem(title: PickerWords.text(.editPaste), action: #selector(NSText.paste(_:)), keyEquivalent: "v"))
        edit.addItem(NSMenuItem(title: PickerWords.text(.editSelectAll), action: #selector(NSText.selectAll(_:)),
                                keyEquivalent: "a"))
        let editItem = NSMenuItem()
        editItem.submenu = edit
        root.addItem(editItem)
        let windows = NSMenu(title: PickerWords.text(.windowMenu))
        windows.addItem(NSMenuItem(title: PickerWords.text(.closeWindow), action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w"))
        let windowItem = NSMenuItem()
        windowItem.submenu = windows
        root.addItem(windowItem)
        let help = NSMenu(title: PickerWords.text(.helpMenu))
        help.addItem(item(SettingsDeclaration.text(SettingsDeclaration.onboarding.title), action: #selector(showWelcome)))
        help.addItem(item(PickerWords.text(.copyDiagnostics), action: #selector(copyDiagnostics)))
        let helpItem = NSMenuItem()
        helpItem.submenu = help
        root.addItem(helpItem)
        NSApp.mainMenu = root
        NSApp.helpMenu = help
    }

    private func activateAppWindow() {
        panel.dismiss()
        activateTitledWindow()
    }

    private func activateTitledWindow() {
        if NSApp.activationPolicy() != .regular {
            previousApp = NSWorkspace.shared.frontmostApplication
            NSApp.setActivationPolicy(.regular)
        }
        NSApp.activate(ignoringOtherApps: true)
    }

    /// Settings, Library, About or another titled Ibis window is open.
    private var ibisWindowOpen: Bool {
        libraryWindow != nil || NSApp.windows.contains { $0.isVisible && $0.styleMask.contains(.titled) }
    }

    private func restoreAccessoryWhenPossible() {
        guard NSApp.activationPolicy() == .regular, !ibisWindowOpen else { return }
        let front = NSApp.isActive
        NSApp.setActivationPolicy(.accessory)
        if front { previousApp?.activate(options: []) }
        previousApp = nil
    }

    private func showLibrary() {
        guard let selection = store.librarySelection else { return }
        activateAppWindow()
        if let libraryWindow, libraryWindow.selection == selection {
            libraryWindow.showWindow(nil)
            return
        }

        libraryWindow?.close()
        let window = LibraryWindow(selection: selection, binary: engineBinary) { [weak self] in
            self?.libraryWindow = nil
        }
        libraryWindow = window
        window.showWindow(nil)
    }

    @objc private func redoFromEditMenu(_ sender: NSMenuItem) {
        if panel.isKeyWindow {
            store.run(.redo)
        } else {
            NSApp.sendAction(Selector(("redo:")), to: nil, from: sender)
        }
    }

    @objc private func undoFromEditMenu(_ sender: NSMenuItem) {
        if panel.isKeyWindow {
            store.run(.undo)
        } else {
            NSApp.sendAction(Selector(("undo:")), to: nil, from: sender)
        }
    }

    @objc private func copyVersion() {
        guard let line = AboutVersion.line() else { return }
        let copied = withUtf8(line) { ibis_native_copy_text($0) }
        NoticeHUD.shared.show(PickerWords.text(copied ? .versionCopied : .versionCopyFailed))
    }

    /// One plain-text report to paste into a bug report: codes and counts,
    /// never titles, keys, paths or citations.
    @objc private func copyDiagnostics() {
        let facts = Diagnostics.facts(shortcutRegistered: shortcuts.active != nil && shortcuts.registrationIssue == nil,
                                      updates: updates.diagnostics)
        Task { [engine] in
            Diagnostics.copy(await engine.diagnostics(facts))
            NoticeHUD.shared.show(PickerWords.text(.diagnosticsCopied))
        }
    }

    @objc private func showSettings() {
        activateAppWindow()
        settings.showWindow(nil)
    }

    private func runStatusAction(_ action: StatusItemMenu.Action) {
        switch action {
        case .open: toggle()
        case .resetPosition: panel.resetPosition()
        case .shortcuts:
            activateAppWindow()
            settings.show(.general)
        case .openLibrary: showLibrary()
        case .recover(.choose): chooseLibrary(missing: nil)
        case let .recover(.locate(_, file)): chooseLibrary(missing: file)
        case .allowPaste:
            PermissionHelper.shared.show(ifEnabled: menuState.pasteEnabled)
        case .settings: showSettings()
        case .about: showAbout()
        case let .update(action): updates.status?.performMenuEntry(action)
        case .quit: quit()
        }
    }

    @objc private func showAbout() {
        activateAppWindow()
        if aboutWindow?.window?.isVisible != true {
            let view = AboutView(engine: engine, icon: NSApp.applicationIconImage, notes: updates.releaseNotes,
                                 copyVersion: { [weak self] in self?.copyVersion() })
            let window = NSWindow(contentViewController: NSHostingController(rootView: view))
            window.title = PickerWords.text(.about)
            window.styleMask = [.titled, .closable]
            window.isReleasedWhenClosed = false
            window.center()
            aboutWindow = NSWindowController(window: window)
        }
        aboutWindow?.showWindow(nil)
    }

    private func item(_ title: String, action: Selector, key: String = "") -> NSMenuItem {
        let item = NSMenuItem(title: title, action: action, keyEquivalent: key)
        item.target = self
        return item
    }

    @objc private func toggle() {
        guard !updates.restarting else { return }
        toggleCount += 1
        if panel.pickerIsOpen { panel.dismiss() } else { summonPicker() }
    }

    private func chooseLibrary(missing: URL?, in window: NSWindow? = nil, fromPicker: Bool = false) {
        guard !updates.restarting, !panel.choosingLibrary, !store.isDelivering else { return }
        panel.choosingLibrary = true
        if let missing {
            chooseLibraryFile(missing: missing, in: window)
            return
        }
        let opening = fromPicker ? store.openingGeneration : nil
        Task {
            let sources = try? await engine.discoverZotero()
            guard window?.isVisible != false, opening == nil || opening == store.openingGeneration else {
                panel.choosingLibrary = false
                return
            }
            if let sources, sources.previousNightlyZotero != nil || sources.zoteroPresence != .absent {
                offerLibrarySources(sources, in: window)
            } else {
                chooseLibraryFile(missing: nil, in: window, extensions: sources?.libraryExtensions)
            }
        }
    }

    private func offerLibrarySources(_ sources: SettingsResult, in window: NSWindow?) {
        let alert = NSAlert()
        alert.alertStyle = .informational
        alert.messageText = PickerWords.text(.chooseTitle)
        let hint: PickerWord = switch (sources.previousNightlyZotero, sources.zoteroPresence) {
        case (.unreadable, _): .previousZoteroUnreadable
        case (_, nil): .zoteroPresenceUnknown
        default: .zoteroLibraryHint
        }
        alert.informativeText = PickerWords.text(hint)
        var zoteroChoices: [LibrarySources.Choice] = []
        if sources.previousNightlyZotero == .available {
            alert.addButton(withTitle: PickerWords.text(.usePreviousZotero))
            zoteroChoices.append(.zotero(restoreNightly: true))
        }
        if sources.zoteroPresence != .absent {
            alert.addButton(withTitle: PickerWords.text(.useZotero))
            zoteroChoices.append(.zotero(restoreNightly: false))
        }
        alert.addButton(withTitle: PickerWords.text(.chooseLibraryFile))
        alert.addButton(withTitle: PickerWords.text(.cancel)).keyEquivalent = "\u{1b}"
        let finished: (NSApplication.ModalResponse) -> Void = { [weak self] response in
            guard let self else { return }
            let index = response.rawValue - NSApplication.ModalResponse.alertFirstButtonReturn.rawValue
            if zoteroChoices.indices.contains(index) {
                self.useLibrary(zoteroChoices[index], fromSettings: window != nil)
            } else if index == zoteroChoices.count {
                self.chooseLibraryFile(missing: nil, in: window, extensions: sources.libraryExtensions)
            } else {
                self.cancelLibraryChoice(in: window)
            }
        }
        if let window {
            alert.beginSheetModal(for: window, completionHandler: finished)
        } else {
            activateTitledWindow()
            finished(alert.runModal())
        }
    }

    private func cancelLibraryChoice(in window: NSWindow?) {
        if let window {
            if window.isVisible { window.makeKey() }
        } else if panel.pickerIsOpen {
            panel.focusSearch()
        }
        panel.choosingLibrary = false
    }

    private func chooseLibraryFile(missing: URL?, in window: NSWindow?, extensions: [String]? = nil) {
        let chooser = NSOpenPanel()
        chooser.prompt = PickerWords.text(.openLibrary)
        chooser.canChooseDirectories = false
        chooser.allowsMultipleSelection = false
        chooser.directoryURL = missing?.deletingLastPathComponent()
        // Settings and the welcome know the extensions once they have read.
        let windowExtensions = window != nil && window === welcomeWindow?.window
            ? welcomeWindow?.libraryExtensions : settingsWindow?.libraryExtensions
        let supported = extensions ?? (window == nil ? store.catalog?.libraryExtensions : windowExtensions) ?? []
        chooser.allowedContentTypes = supported.compactMap { UTType(filenameExtension: $0) }
        if window == nil { activateTitledWindow() }
        let fromSettings = window != nil
        let finished: (NSApplication.ModalResponse) -> Void = { [weak self] response in
            guard let self else { return }
            guard response == .OK, let file = chooser.url?.standardizedFileURL else {
                self.cancelLibraryChoice(in: window)
                return
            }
            self.useLibrary(.file(file), fromSettings: fromSettings)
        }
        if let window { chooser.beginSheetModal(for: window, completionHandler: finished) }
        else { chooser.begin(completionHandler: finished) }
    }

    /// The engine validates a chosen source before saving it.
    private func useLibrary(_ choice: LibrarySources.Choice, fromSettings: Bool) {
        guard !updates.restarting else { return }
        panel.choosingLibrary = true
        Task {
            defer { panel.choosingLibrary = false }
            do {
                let saved = try await libraries.replace(with: choice, using: engine)
                menuState.appliedSettings(saved)
                statusMenu.update()
                store.useSavedLibrary()
                settingsWindow?.didSave(saved)
                welcomeWindow?.didSave(saved)
                if !fromSettings {
                    if panel.pickerIsOpen { panel.focusSearch() }
                    else { summonPicker() }
                }
            } catch {
                if !fromSettings {
                    if !panel.pickerIsOpen { summonPicker() }
                    store.reportLibraryChoice(libraries)
                }
            }
        }
    }

    @objc private func quit() { NSApp.terminate(nil) }

    /// After a delivery the bird in the menu bar nods once; never with Reduce Motion.
    private func nod() {
        guard !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion, let button = status.button else { return }
        button.wantsLayer = true
        guard let layer = button.layer else { return }
        let nod = CAKeyframeAnimation(keyPath: "transform.rotation.z")
        nod.values = [0, -0.18, 0.08, 0]
        nod.keyTimes = [0, 0.35, 0.7, 1]
        nod.duration = 0.45
        nod.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
        layer.anchorPoint = CGPoint(x: 0.5, y: 0.5)
        layer.position = CGPoint(x: button.bounds.midX, y: button.bounds.midY)
        layer.add(nod, forKey: "nod")
    }
}
