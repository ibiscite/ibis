import AppKit
import Carbon
import CIbisNative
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
private final class PickerApp: NSObject, NSApplicationDelegate, NSMenuDelegate {
    private enum LibraryChoice {
        case file(URL)
        case zotero(restoreNightly: Bool)
    }

    private struct Launch {
        let file: URL?
        let show: Bool
        let appearance: NSAppearance.Name?

        init() {
            let arguments = CommandLine.arguments
            file = arguments.firstIndex(of: "--file").flatMap { index in
                guard arguments.indices.contains(index + 1) else { return nil }
                return URL(fileURLWithPath: arguments[index + 1]).standardizedFileURL
            }
            show = arguments.contains("--show")
            appearance = arguments.firstIndex(of: "--appearance").flatMap { index in
                guard arguments.indices.contains(index + 1) else { return nil }
                return arguments[index + 1] == "dark" ? .darkAqua : .aqua
            }
        }
    }

    private let launch = Launch()
    private let engineBinary = Bundle.main.bundleURL.appendingPathComponent("Contents/MacOS/ibis")
    private lazy var engine = EngineClient(binary: engineBinary)
    private lazy var store = PickerStore(engine: engine, file: launch.file)
    private lazy var panel: PickerPanel = {
        let panel = PickerPanel(store: store, chooseLibrary: { [weak self] missing in
            self?.chooseLibrary(missing: missing, fromPicker: true)
        }, useLibrary: { [weak self] file in
            guard let self, !self.panel.choosingLibrary, !self.store.isDelivering else { return }
            self.useLibrary(.file(file), fromSettings: false)
        })
        panel.openSettings = { [weak self] in self?.showSettings() }
        panel.openLibrary = { [weak self] in self?.showLibrary() }
        store.needsPasteAccess = { PermissionHelper.shared.showAtPaste() }
        store.didDeliver = { [weak self] in self?.nod() }
        store.didCopy = { NoticeHUD.shared.show($0) }
        return panel
    }()
    private lazy var settings = NativeSettingsWindow(engine: engine, shortcuts: shortcuts, chooseLibrary: {
        [weak self] window, missing in self?.chooseLibrary(missing: missing, in: window)
    }, libraryInUse: { [weak self] in
        self?.store.catalog?.library?.file.map(URL.init(fileURLWithPath:)) ?? self?.store.file
    }, applied: { [weak self] saved, resetText in
        self?.store.applySettings(saved, resetTextSize: resetText)
    })
    private var libraryWindow: LibraryWindow?
    private var previousApp: NSRunningApplication?
    private let status = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
    private let openItem = NSMenuItem(title: PickerWords.text(.open), action: #selector(toggle), keyEquivalent: "")
    private let secureInputItem = NSMenuItem(title: PickerWords.text(.secureInputShortcut), action: nil, keyEquivalent: "")
    private lazy var shortcuts: OpeningShortcuts = OpeningShortcuts(engine: engine, action: { [weak self] in
        guard let self else { return }
        if shortcuts.recording { shortcuts.cancelRecording() }
        else { toggle() }
    }, updateMenu: { [weak self] shortcut in
        guard let self else { return }
        let title = PickerWords.text(.open)
        let key = shortcut?.menuKey ?? ""
        if let shortcut, key.isEmpty { openItem.title = "\(title) (\(shortcut.label))" }
        else { openItem.title = title }
        openItem.keyEquivalent = key
        openItem.keyEquivalentModifierMask = shortcut?.modifiers ?? []
        openItem.toolTip = shortcut == nil ? PickerWords.text(.missingShortcut) : nil
    })
    private var layoutObserver: NSObjectProtocol?
    private var windowObserver: NSObjectProtocol?
    // AppKit may send a file-open event before the app finishes launching.
    private var launchToggleRequests: [OpaquePointer]? = []

    func applicationDidFinishLaunching(_ notification: Notification) {
        if let path = Bundle.main.path(forResource: "ibis-menu-bar", ofType: "png"),
           let image = NSImage(contentsOfFile: path) {
            image.isTemplate = true
            image.size = NSSize(width: 18, height: 18)
            status.button?.image = image
        } else {
            status.button?.title = PickerWords.text(.app)
        }
        status.button?.setAccessibilityLabel(PickerWords.text(.app))
        let menu = NSMenu()
        openItem.target = self
        menu.delegate = self
        menu.addItem(openItem)
        secureInputItem.isHidden = true
        menu.addItem(secureInputItem)
        menu.addItem(item(PickerWords.text(.choose), action: #selector(chooseLibraryItem)))
        menu.addItem(item(PickerWords.text(.allowPaste), action: #selector(showPasteSettings)))
        menu.addItem(.separator())
        menu.addItem(item(PickerWords.text(.settings), action: #selector(showSettings), key: ","))
        menu.addItem(item(PickerWords.text(.about), action: #selector(showAbout)))
        menu.addItem(.separator())
        menu.addItem(item(PickerWords.text(.quit), action: #selector(quit), key: "q"))
        status.menu = menu
        installAppMenu()
        windowObserver = NotificationCenter.default.addObserver(forName: NSWindow.willCloseNotification,
                                                                 object: nil, queue: .main) { [weak self] _ in
            Task { @MainActor in self?.restoreAccessoryWhenPossible() }
        }
        shortcuts.start()
        layoutObserver = DistributedNotificationCenter.default().addObserver(
            forName: Notification.Name(kTISNotifySelectedKeyboardInputSourceChanged as String),
            object: nil, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.shortcuts.layoutChanged() }
        }
        if let appearance = launch.appearance { NSApp.appearance = NSAppearance(named: appearance) }
        if let state = ReviewState.requested {
            Task { await state.run(panel: panel, settings: settings) }
        } else if launch.show {
            panel.summon()
        }
        let requests = launchToggleRequests
        launchToggleRequests = nil
        requests?.forEach { _ = answerToggle($0) }
    }

    func application(_ application: NSApplication, openFile filename: String) -> Bool {
        guard let receipt = filename.withCString({ ibis_native_open_toggle($0) }) else { return false }
        if launchToggleRequests != nil {
            launchToggleRequests?.append(receipt)
            // AppKit accepts the file now. The CLI waits for the actual toggle.
            return true
        }
        return answerToggle(receipt)
    }

    private func answerToggle(_ receipt: OpaquePointer) -> Bool {
        let current = ibis_native_toggle_is_current(receipt)
        if current { toggle() }
        return ibis_native_answer_toggle(receipt, current)
    }

    func menuWillOpen(_ menu: NSMenu) {
        secureInputItem.isHidden = !ibis_native_secure_input_enabled()
    }

    func applicationWillTerminate(_ notification: Notification) {
        if let layoutObserver { DistributedNotificationCenter.default().removeObserver(layoutObserver) }
        if let windowObserver { NotificationCenter.default.removeObserver(windowObserver) }
    }

    private func installAppMenu() {
        let menu = NSMenu()
        menu.addItem(item(PickerWords.text(.about), action: #selector(showAbout)))
        menu.addItem(.separator())
        menu.addItem(item(PickerWords.text(.settings), action: #selector(showSettings), key: ","))
        menu.addItem(.separator())
        menu.addItem(item(PickerWords.text(.quit), action: #selector(quit), key: "q"))
        let root = NSMenu()
        let application = NSMenuItem()
        application.submenu = menu
        root.addItem(application)
        let windows = NSMenu(title: PickerWords.text(.windowMenu))
        windows.addItem(NSMenuItem(title: PickerWords.text(.closeWindow), action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w"))
        let windowItem = NSMenuItem()
        windowItem.submenu = windows
        root.addItem(windowItem)
        NSApp.mainMenu = root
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

    private func restoreAccessoryWhenPossible() {
        guard NSApp.activationPolicy() == .regular, libraryWindow == nil,
              !NSApp.windows.contains(where: { $0.isVisible && $0.styleMask.contains(.titled) }) else { return }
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

    @objc private func showSettings() {
        activateAppWindow()
        settings.showWindow(nil)
    }

    @objc private func showPasteSettings() {
        settings.showPaste()
        showSettings()
    }

    @objc private func showAbout() {
        Task {
            let saved = try? await engine.settings(.readOnly)
            var options: [NSApplication.AboutPanelOptionKey: Any] = [.applicationName: PickerWords.text(.app)]
            if let saved { options[.applicationVersion] = saved.version }
            activateAppWindow()
            NSApp.orderFrontStandardAboutPanel(options: options)
        }
    }

    private func item(_ title: String, action: Selector, key: String = "") -> NSMenuItem {
        let item = NSMenuItem(title: title, action: action, keyEquivalent: key)
        item.target = self
        return item
    }

    @objc private func toggle() {
        if panel.pickerIsOpen { panel.dismiss() } else { panel.summon() }
    }

    @objc private func chooseLibraryItem() { chooseLibrary(missing: nil) }

    private func chooseLibrary(missing: URL?, in window: NSWindow? = nil, fromPicker: Bool = false) {
        guard !panel.choosingLibrary, !store.isDelivering else { return }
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
        var zoteroChoices: [LibraryChoice] = []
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
        let supported = extensions ?? (window == nil ? store.catalog?.libraryExtensions ?? [] : settings.libraryExtensions)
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
    private func useLibrary(_ choice: LibraryChoice, fromSettings: Bool) {
        panel.choosingLibrary = true
        if fromSettings { settings.setLibraryBusy(true) }
        Task {
            defer {
                panel.choosingLibrary = false
                if fromSettings { settings.setLibraryBusy(false) }
            }
            do {
                let saved: SettingsResult
                switch choice {
                case .file(let file): saved = try await engine.chooseLibrary(file)
                case .zotero(let restoreNightly): saved = try await engine.chooseZotero(restoreNightly: restoreNightly)
                }
                store.useSavedLibrary()
                if fromSettings {
                    settings.didSelectLibrary(saved)
                } else if panel.pickerIsOpen {
                    panel.focusSearch()
                } else {
                    panel.summon()
                }
            } catch {
                if fromSettings {
                    settings.didRejectLibrary(error)
                } else {
                    if !panel.pickerIsOpen { panel.summon() }
                    store.reportLibraryChoice(error)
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
