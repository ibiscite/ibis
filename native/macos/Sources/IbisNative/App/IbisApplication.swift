import AppKit
import CIbisNative
import Carbon
import Combine
import SwiftUI
import UniformTypeIdentifiers
import UserNotifications

@main
struct IbisApplication {
    @MainActor
    static func showDemo() { (NSApp.delegate as? PickerApp)?.showDemo() }

    @MainActor
    static func main() {
        if Bundle.main.bundleURL.path.hasPrefix("/Volumes/") {
            let install = Process()
            install.executableURL = Bundle.main.bundleURL.appendingPathComponent("Contents/MacOS/ibis")
            install.arguments = ["__install_image"]
            do {
                try install.run()
                install.waitUntilExit()
                if install.terminationStatus == 0 { return }
            } catch {
                // Finder can still copy the app from the image.
            }
        }
        var refusal = [UInt8](repeating: 0, count: 512)
        let length = ibis_native_refusal(&refusal, refusal.count)
        if length > 0 {
            NSApplication.shared.setActivationPolicy(.regular)
            let alert = NSAlert()
            alert.messageText = String(decoding: refusal.prefix(length), as: UTF8.self)
            alert.runModal()
            exit(EXIT_FAILURE)
        }
        PickerWords.useDirection()
        let application = NSApplication.shared
        let delegate = PickerApp()
        application.delegate = delegate
        delegate.installSystemActions()
        application.setActivationPolicy(ReviewState.requested?.capturesKeyWindow == true ? .regular : .accessory)
        withExtendedLifetime(delegate) { application.run() }
    }
}

@MainActor
private final class PickerApp: NSObject, NSApplicationDelegate, NSMenuItemValidation, UNUserNotificationCenterDelegate {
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
    private lazy var previewEngine = engine.separateConnection()
    private lazy var systemActions = MacSystemActions(engine: engine.separateConnection(),
                                                       libraryFile: { [weak self] in self?.store.file },
                                                       open: { [weak self] in self?.openFromSystem($0) == true })
    private lazy var systemIngress = SystemIngress(actions: systemActions)
    private lazy var loginItem = LoginItem()
    private lazy var store = SceneDriver(engine: engine, file: launch.file)
    private lazy var panel: CitationWindow = {
        let panel = CitationWindow(store: store, chooseLibrary: { [weak self] missing in
            self?.chooseLibrary(missing: missing, fromPicker: true)
        }, defaults: OwnPreferences.store)
        panel.openReader = { [weak self] request in self?.showPreview(request, fromPicker: true) }
        store.login = loginItem
        store.readyVersion = { [weak self] in
            guard let status = self?.updates.status, status.isReady else { return nil }
            return status.value
        }
        store.restartUpdate = { [weak self] version in
            guard let self, store.readyVersion?() == version, !store.isDelivering,
                  store.settled, store.citation.isEmpty, self.panel.field.stringValue.isEmpty else { return false }
            self.panel.dismiss()
            await store.dismissal?.value
            guard store.readyVersion?() == version else { return false }
            return updates.status?.restartWhenFree() == true
        }
        if !OwnPreferences.forTests, ReviewState.requested == nil { store.report = CrashReports.latest() }
        panel.reviewAdditions = { [weak self] in self?.showHome(list: .addedByAi) }
        panel.openSettings = { [weak self] in self?.showSettings() }
        panel.openHome = { [weak self] references in self?.showHome(references: references) }
        panel.shareDraft = { [weak self] items in
            guard let self, !updates.restarting, !items.isEmpty else { return false }
            showHome(references: items, shareDraft: true)
            return true
        }
        store.showCited = { [weak self] in self?.showHome(list: .citedSinceOpening) }
        store.checkLibrary = { [weak self] in self?.showHome(checkLibrary: true) }
        store.checkDocument = { [weak self] file in self?.showHome(document: file) }
        store.addReference = { [weak self] in self?.addReference() }
        store.didDeliver = { [weak self] in
            guard let self else { return }
            if store.smallSurprises { statusMenu.dip() }
            homeWindow?.store.updateCited()
            Task { @MainActor [weak self] in
                guard let self, let saved = try? await engine.readSettings() else { return }
                menuState.updateRecent(saved)
                statusMenu.update()
            }
        }
        store.didReceiveDelivery = { text, effect in
            guard case .writeFailed = effect, Bundle.main.bundleURL.pathExtension == "app" else {
                NoticeHUD.shared.show(text)
                return
            }
            Task { @MainActor in
                let center = UNUserNotificationCenter.current()
                guard await center.notificationSettings().authorizationStatus == .authorized else {
                    NoticeHUD.shared.show(text)
                    return
                }
                let content = UNMutableNotificationContent()
                content.title = "Ibis"
                content.body = text
                do {
                    try await center.add(UNNotificationRequest(identifier: "delivery", content: content, trigger: nil))
                } catch {
                    NoticeHUD.shared.show(text)
                }
            }
        }
        return panel
    }()
    private var settingsWindow: NativeSettingsWindow?
    /// The last notice shown about a project's bibliography.
    private var projectNotice: UInt64 = 0
    private var previewWindows: [UUID: PreviewWindow] = [:]
    private lazy var commandMenu = CommandMenu(picker: panel)
    private var recentPreviews: [(id: UUID, identity: String, request: PreviewOpenRequest, title: String)] = []
    private var quoteOffers = QuoteOffers() {
        didSet {
            guard oldValue.action?.id != quoteOffers.action?.id else { return }
            statusMenu.quoteAction = quoteOffers.action
            homeWindow?.store.quoteAction = quoteOffers.action
        }
    }
    private lazy var editorRequests = EditorRequests(engine: engine.separateConnection(), open: { [weak self] id in
        guard let self, !updates.restarting, !store.isDelivering, !panel.choosingLibrary else { return false }
        panel.summon(editor: id)
        return true
    }, ended: { [weak self] id in
        guard let self, store.editor == id else { return }
        panel.dismiss(forDelivery: true)
    })

    private var settings: NativeSettingsWindow {
        if let settingsWindow { return settingsWindow }
        let window = NativeSettingsWindow(
            engine: engine, shortcuts: shortcuts, loginItem: loginItem,
            libraries: libraries,
            reloadLibrary: { [weak self] in self?.reloadLibrary() },
            chooseLibrary: { [weak self] window in self?.chooseLibrary(missing: nil, in: window) },
            aiAdditions: aiAdditions,
            updates: updates.status ?? ReviewState.requested?.updateStatus,
            updateFacts: { [weak self] in self?.updates.diagnostics },
            applied: { [weak self] saved in
                guard let self else { return }
                store.applySettings(saved)
                menuState.appliedSettings(saved)
                statusMenu.update()
                systemActions.spotlight.refresh(using: systemActions, settingsChanged: true)
            }
        )
        settingsWindow = window
        return window
    }
    private var welcomeWindow: WelcomeWindow?
    private var demoWindow: DemoWindow?

    /// The Demo: its own settings, the sample library and a pretend document. Never forced.
    fileprivate func showDemo() {
        guard !updates.restarting else { return }
        if panel.pickerIsOpen { panel.dismiss() }
        if demoWindow == nil {
            guard let session = DemoSession.start(binary: engineBinary) else {
                NSSound.beep()
                return
            }
            installDemo(session)
        }
        activateTitledWindow()
        demoWindow?.showWindow(nil)
        demoWindow?.window?.makeKeyAndOrderFront(nil)
    }
    private func installDemo(_ session: DemoSession) {
        demoWindow = DemoWindow(session: session, shortcut: { [weak self] in self?.shortcuts.active?.label },
                                replace: { [weak self] window, source in self?.replaceDemo(window, source: source) },
                                ended: { [weak self] in self?.demoWindow = nil })
    }

    private func replaceDemo(_ current: DemoWindow, source: URL?) {
        Task { [weak self, weak current, engineBinary] in
            let replacement: DemoSession?
            if let source { replacement = await DemoSession.importing(binary: engineBinary, source: source) }
            else { replacement = DemoSession.start(binary: engineBinary) }
            guard let self, let current, demoWindow === current else {
                replacement?.end()
                return
            }
            guard let replacement else { current.reportImportFailure(); return }
            replacement.document.scale = current.session.document.scale
            replacement.document.presenting = current.session.document.presenting
            current.close()
            installDemo(replacement)
            showDemo()
        }
    }

    /// Accepted toggles, so a launch still reading settings yields to one.
    private var toggleCount = 0
    private var offeredWelcome = false

    private var welcome: WelcomeWindow {
        if let welcomeWindow { return welcomeWindow }
        let window = WelcomeWindow(
            engine: engine, shortcuts: shortcuts, loginItem: loginItem, libraries: libraries,
            updates: updates.status ?? ReviewState.requested?.updateStatus,
            useSource: { [weak self] window, source in self?.useLibrarySource(source, in: window) },
            tryPractice: { [weak self] in
                guard let self, let welcomeWindow, !updates.restarting, !panel.pickerIsOpen else { return }
                panel.summonPractice(welcomeWindow.setup)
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
        window.dismissPractice = { [weak self] in
            guard let self, store.practiceDestination != nil else { return }
            panel.dismiss()
        }
        store.practiceProgress = { [weak window] in window?.practiceProgress($0) }
        store.useOwnLibrary = { [weak self, weak window] in
            guard let self, let window, window.window?.isVisible == true, window.setup.practising else { return false }
            panel.dismiss(forDelivery: true)
            window.setup.send(.skip)
            window.window?.makeKey()
            return true
        }
        store.practiceCompleted = { [weak self, weak window] citation, items in
            // Queue the citation before returning focus can cancel practice.
            guard let window, window.setup.practising, let host = window.window, host.isVisible else { return false }
            window.completePractice(citation, items)
            self?.panel.dismiss(forDelivery: true)
            host.makeKey()
            return true
        }
        welcomeWindow = window
        return window
    }

    private lazy var updates = AppUpdates(picker: { [weak self] in
        // An update waits for a save, as it does for a citation.
        guard let self, homeWindow?.store.saving != true else { return nil }
        return (panel, store)
    }, isIdle: { [weak self] in
        guard let self else { return false }
        return !shortcuts.recording && !PermissionHelper.shared.isShowing && !ibisWindowOpen
    }, showForm: { [weak self] in
        FormHold.shared.hold() || self?.homeWindow?.showForm() == true
    })

    private var homeWindow: HomeWindow?
    /// Quit was asked for and waits for a save.
    private var quitting = false
    private lazy var aiAdditions = AiAdditions(engine: engine.separateConnection()) { [weak self] in
        self?.runStatusAction(.reviewAiAdditions)
    }
    private lazy var aiSettingsEngine = engine.separateConnection()
    private var settingsUpdates: Task<Void, Never>?
    private var statusUpdates: Task<Void, Never>?
    private var lastAiRequest: Date?
    private var pdfIndexStatus: String?
    private var launchDocument: URL?
    private var canPauseAi = false
    private var launchSystemOpening: MacSystemActions.Opening?
    private var previousApp: NSRunningApplication?
    private let status = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
    private lazy var libraries = LibrarySources(sessionFile: launch.file)
    private lazy var menuState = StatusItemMenu.State(libraries: libraries)
    private var menuCatalog: AnyCancellable?
    private var usedLibrary: AnyCancellable?
    private var reloadingLibrary = false
    private lazy var statusMenu = StatusItemMenu(snapshot: { [unowned self] in
        .init(shortcut: shortcuts.active, shortcutIssue: shortcuts.registrationIssue, secureInput: PermissionHelper.shared.secureInputEnabled,
              library: menuState.library, paste: menuState.paste,
              pasteGranted: ibis_native_paste_granted(), aiPaused: menuState.aiPaused,
              canPauseAi: canPauseAi, monochrome: menuState.monochrome, lastAiRequest: lastAiRequest,
              pdfIndexStatus: pdfIndexStatus, recent: menuState.recent, newerSettings: menuState.newerSettings)
    }, updateEntry: { [weak self] in
        self?.updates.status?.menuEntry
    }, perform: { [weak self] action in self?.runStatusAction(action) })
    private lazy var shortcuts: OpeningShortcuts = OpeningShortcuts(engine: engine, action: { [weak self] in
        guard let self else { return }
        if shortcuts.recording { shortcuts.cancelRecording() }
        else {
            togglePicker(writerToken: nil, shortcut: true)
        }
    }, updateMenu: { [weak self] _ in self?.statusMenu.update() })
    private var layoutObserver: NSObjectProtocol?
    /// Settings' Appearance is for every window, menu and dialog, not only the picker.
    private var appAppearance: AnyCancellable?
    private var windowObserver: NSObjectProtocol?
    // AppKit may send a file-open event before the app finishes launching.
    private var launchToggleRequests: [OpeningToggle]? = []
    private var launchPreviewRequests: [PreviewReceipt] = []

    func installSystemActions() {
        MacSystemActions.current = systemActions
        systemIngress.registerURLHandler()
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        if Bundle.main.bundleURL.pathExtension == "app" {
            UNUserNotificationCenter.current().delegate = self
        }
        ibis_native_watch_own_copies()
        AccessibilityWindow.warmUp()
        FormHold.shared.start()
        // Every way to choose a library ends in `libraries`, so an open window never keeps an earlier one.
        usedLibrary = libraries.changes.sink { [weak self] in
            guard let self else { return }
            homeWindow?.show(homeStore(libraryFile: libraries.sessionFile))
        }
        let loginItem = PickerOpening.launchedAsLoginItem(NSAppleEventManager.shared().currentAppleEvent)
        let afterUpdate = UpdateRelaunch.consume()
        // Packs copied in an earlier session are no longer on the clipboard as files.
        statusMenu.attach(to: status)
        NSApp.servicesProvider = systemIngress
        if let button = status.button {
            _ = StatusItemDrop(button: button) { [weak self] in self?.dropOnBird($0) == true }
        }
        if ReviewState.requested == nil {
            settingsUpdates = Task { [weak self, engine] in
                while !Task.isCancelled {
                    do {
                        for try await _ in try await engine.settingsChanges() {
                            await self?.refreshChangedSettings()
                        }
                    } catch {
                        do { try await Task.sleep(for: .seconds(2)) } catch { return }
                    }
                }
            }
            editorRequests.start(additions: { [weak self] state in
                self?.statusUpdates?.cancel()
                if state != nil { self?.statusUpdates = Task { [weak self] in await self?.refreshStatus() } }
                self?.statusMenu.updateAiAdditions(label: state?.label ?? "", count: Int(state?.count ?? 0))
                guard let self else { return }
                let previous = Set(aiAdditions.state?.confirmations.map(\.id) ?? [])
                aiAdditions.changed(state)
                // Keep incoming requests together. A modal answer to the first
                // one would prevent the person from seeing the next one.
                if let state, state.confirmations.contains(where: { !previous.contains($0.id) }) {
                    NoticeHUD.shared.show(state.label, actionTitle: PickerWords.text(.reviewAdditions)) { [weak self] in
                        self?.aiAdditions.showReview()
                    }
                }
            }, quote: { [weak self] offer, label in
                self?.quoteOffers.replace(offer, label: label)
            }, project: { [weak self] in self?.projectChanged(undo: $0, open: $1, notice: $2) })
        }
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
        if ReviewState.requested != .home {
            shortcuts.start { [weak self] saved in
                guard let self else { return }
                store.smallSurprises = saved.preferences.smallSurprises
                // The picker is placed before its first opening's snapshot arrives.
                store.pickerPlacement = saved.preferences.pickerPlacement
                store.appearance = saved.preferences.appearance
                store.homeShortcuts = saved.homeShortcuts
                menuState.seed(from: saved)
                statusMenu.update()
                // macOS dropped the paste grant during the update: ask again now, not at the next paste.
                if afterUpdate?.lost == true { PermissionHelper.shared.show(ifEnabled: saved.preferences.paste) }
            }
        }
        layoutObserver = DistributedNotificationCenter.default().addObserver(
            forName: Notification.Name(kTISNotifySelectedKeyboardInputSourceChanged as String),
            object: nil, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.shortcuts.layoutChanged()
            }
        }
        if let appearance = launch.appearance {
            NSApp.appearance = NSAppearance(named: appearance)
        } else {
            appAppearance = store.$appearance.removeDuplicates().sink { NSApp.appearance = $0.native }
        }
        let requests = launchToggleRequests ?? []
        let previews = launchPreviewRequests
        launchToggleRequests = nil
        launchPreviewRequests = []
        if let state = ReviewState.requested {
            Task {
                await state.run(panel: panel, engine: engine, settings: settings, welcome: { [unowned self] in welcome },
                                demo: { [unowned self] in
                    showDemo()
                    return demoWindow
                },
                                home: { [unowned self] in
                    showHome()
                    return homeWindow
                }, status: status)
            }
        } else if !previews.isEmpty {
            previews.forEach { _ = answerPreview($0) }
        } else if let launchDocument {
            self.launchDocument = nil
            use([launchDocument])
        } else if let launchSystemOpening {
            self.launchSystemOpening = nil
            _ = openFromSystem(launchSystemOpening)
        } else {
            open(for: .launch(loginItem: loginItem, pendingToggle: !requests.isEmpty,
                              afterUpdate: afterUpdate != nil, showRequested: launch.show))
        }
        requests.forEach { _ = answerToggle($0) }
        updates.status?.changed = { [weak self] in self?.updateChanged() }
        if ReviewState.requested == nil {
            updates.start(engine: engine)
            IntegrationPane.start(engine: engine.separateConnection(), binary: engineBinary)
            WordPane.shared.start(binary: engineBinary)
            GoogleDocs.start(binary: engineBinary)
        }
    }

    /// The menus follow the updater, and a staged update offers one picker notice.
    private func updateChanged() {
        statusMenu.update()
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
        if homeWindow?.window?.isVisible == true {
            homeWindow?.showWindow(nil)
            return true
        }
        if hasVisibleWindows, settingsWindow?.window?.isMainWindow == true || welcomeWindow?.window?.isMainWindow == true {
            return true
        }
        showPicker(for: .reopen)
        return false
    }

    private func open(for request: PickerOpening) {
        guard request.shouldShow else { return }
        guard launch.file == nil else { return showPicker(for: request) }
        let toggles = toggleCount
        Task {
            let saved = try? await engine.readSettings()
            // A toggle while the engine answered has already opened or closed Ibis.
            guard toggles == toggleCount else { return }
            if let saved { store.pickerPlacement = saved.preferences.pickerPlacement }
            if let saved, !offeredWelcome, saved.firstRun, !panel.pickerIsOpen {
                offeredWelcome = true
                showHome(section: .library)
                showWelcome()
            } else { showPicker(for: request) }
        }
    }

    @objc private func showWelcome() {
        guard !updates.restarting else { return }
        activateAppWindow()
        welcome.showWindow(nil)
    }

    private func showPicker(for request: PickerOpening) {
        guard request.shouldShow, !updates.restarting, !panel.pickerIsOpen else { return }
        shortcuts.enableRegistration()
        summonPicker()
    }

    private func summonPicker() {
        panel.summon()
    }

    private func lookUpReference(_ text: String) -> Bool {
        guard !updates.restarting else { return false }
        return panel.lookup(text)
    }

    private func openFromSystem(_ opening: MacSystemActions.Opening) -> Bool {
        guard !updates.restarting, !panel.choosingLibrary, !store.isDelivering else { return false }
        if launchToggleRequests != nil {
            launchSystemOpening = opening
            return true
        }
        switch opening {
        case let .picker(input):
            let query = input.flatMap(SystemPickerLink.clean)
            guard input == nil || query != nil else { return false }
            toggleCount += 1
            panel.summonFromSystem(query)
        case let .reviewReference(input):
            let text = input.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !text.isEmpty, text.utf8.count <= 64 * 1024, lookUpReference(text) else { return false }
            toggleCount += 1
        }
        return true
    }

    func application(_ application: NSApplication, continue userActivity: NSUserActivity,
                     restorationHandler: @escaping ([any NSUserActivityRestoring]) -> Void) -> Bool {
        systemIngress.continueReference(userActivity)
    }

    private func dropOnBird(_ content: StatusItemDrop.Content) -> Bool {
        switch content {
        case let .files(files): use(files)
        case let .text(text): openFromSystem(.picker(text))
        }
    }

    /// The engine says what files dropped on the picker or the bird, or opened with Ibis, are for.
    @discardableResult
    private func use(_ files: [URL], onPicker: Bool = false) -> Bool {
        guard !updates.restarting, !panel.choosingLibrary, !store.isDelivering else { return false }
        route(files, onPicker: onPicker)
        return true
    }

    /// The Finder's Open With comes here too, whatever the picker is doing.
    /// Closing the picker takes back what was dropped on it, also when it was opened again since.
    private func route(_ files: [URL], onPicker: Bool = false) {
        let opening = store.openingGeneration
        var takenBack: Bool { onPicker && (!panel.pickerIsOpen || store.openingGeneration != opening) }
        Task {
            do {
                let dropped = try await engine.dropped(files, on: .picker)
                guard !takenBack else { return }
                switch dropped {
                case let .openLibrary(path): useLibrary(.file(URL(fileURLWithPath: path)), fromSettings: false)
                case let .lookUpPdf(path): _ = panel.lookup(path)
                case let .openDocument(path): showHome(document: URL(fileURLWithPath: path))
                case let .refused(text): panel.refuse(text)
                case .`import`: throw LinkError.invalidFrame
                }
            } catch where takenBack {
            } catch { panel.refuse(pickerError(error)) }
        }
    }

    func application(_ application: NSApplication, openFile filename: String) -> Bool {
        if URL(fileURLWithPath: filename).pathExtension == PreviewReceipt.fileExtension {
            guard let receipt = PreviewReceipt(file: filename), !updates.restarting else { return false }
            if launchToggleRequests != nil {
                launchPreviewRequests.append(receipt)
                return true
            }
            return answerPreview(receipt)
        }
        guard let receipt = OpeningToggle(file: filename) else {
            guard !updates.restarting else { return false }
            let document = URL(fileURLWithPath: filename)
            if launchToggleRequests != nil { launchDocument = document }
            else { route([document]) }
            return true
        }
        if launchToggleRequests != nil {
            launchToggleRequests?.append(receipt)
            // AppKit accepts the file now. The CLI waits for the actual toggle.
            return true
        }
        return answerToggle(receipt)
    }

    private func answerToggle(_ receipt: OpeningToggle) -> Bool {
        receipt.answer(when: !updates.restarting) { togglePicker(writerToken: receipt.writerToken) }
    }

    private func answerPreview(_ receipt: PreviewReceipt) -> Bool {
        receipt.answer { [weak self] request, find in self?.showPreview(request, find: find) }
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        if quitting { return .terminateLater }
        // Once an update restarts Ibis, it has already looked at the forms.
        if !updates.restarting, FormHold.shared.hold() { return .terminateCancel }
        guard homeWindow?.store.saving == true || Save.underWay || settingsWindow?.hasDrafts == true else {
            return updates.canTerminate ? .terminateNow : .terminateCancel
        }
        // What is being saved in any window is nowhere else yet. If it can't be saved, it stays on screen and so does Ibis.
        quitting = true
        Task {
            var form = homeWindow?.store.saving == true
            let failed = Save.failed
            let settingsReady = await settingsWindow?.finishEditing() ?? true
            while homeWindow?.store.saving == true || Save.underWay {
                form = form || homeWindow?.store.saving == true
                try? await Task.sleep(for: .milliseconds(100))
            }
            quitting = false
            let kept = !settingsReady || settingsWindow?.hasDrafts == true
                || form && homeWindow?.store.unsaved == true || failed != Save.failed
            sender.reply(toApplicationShouldTerminate: !kept && !FormHold.shared.hold() && updates.canTerminate)
        }
        return .terminateLater
    }

    func applicationWillTerminate(_ notification: Notification) {
        settingsUpdates?.cancel()
        statusUpdates?.cancel()
        if ReviewState.requested == nil { aiAdditions.stop() }
        homeWindow?.store.close()
        WordPane.shared.stop()
        if ReviewState.requested == nil { editorRequests.stop() }
        if let layoutObserver { DistributedNotificationCenter.default().removeObserver(layoutObserver) }
        if let windowObserver { NotificationCenter.default.removeObserver(windowObserver) }
    }

    private func installAppMenu() {
        let menu = NSMenu()
        menu.addItem(item(PickerWords.text(.about), action: #selector(showAbout)))
        menu.addItem(item(PickerWords.text(.copyVersion), action: #selector(copyVersion)))
        menu.addItem(item(PickerWords.text(.openIbisWindow), action: #selector(openHomeWindow)))
        if updates.status != nil { menu.addItem(item(PickerWords.text(.checkForUpdates), action: #selector(checkForUpdates(_:)))) }
        menu.addItem(.separator())
        menu.addItem(item(PickerWords.text(.appTraySettings), action: #selector(showSettings), key: ","))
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
        let commands = NSMenu(title: PickerWords.text(.paletteActionsTitle))
        commands.delegate = commandMenu
        let commandItem = NSMenuItem()
        commandItem.submenu = commands
        root.addItem(commandItem)
        let windows = NSMenu(title: PickerWords.text(.windowMenu))
        windows.addItem(NSMenuItem(title: PickerWords.text(.closeWindow), action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w"))
        let windowItem = NSMenuItem()
        windowItem.submenu = windows
        root.addItem(windowItem)
        let help = NSMenu(title: PickerWords.text(.helpMenu))
        HelpMenu.add(to: help, target: self, action: #selector(runHelpItem(_:)))
        let helpItem = NSMenuItem()
        helpItem.submenu = help
        root.addItem(helpItem)
        NSApp.mainMenu = root
        NSApp.windowsMenu = windows
        NSApp.helpMenu = help
    }

    private func activateAppWindow() {
        if !panel.checkingLibrary { panel.dismiss() }
        activateTitledWindow()
    }

    private func showPreview(_ requested: PreviewOpenRequest, title: String = "", find: String? = nil,
                             fromPicker: Bool = false, beside text: PickerPlacement.Text? = nil) {
        guard !updates.restarting else { return }
        let key = requested.withLibraryFallback(store.file?.path)
        let request = fromPicker ? requested : key
        let identifier = UUID()
        let client = fromPicker ? store.previewClient : PreviewClient(engine: previewEngine)
        let reader = PreviewReader(client: client, request: request, title: title, find: find,
            connectedPicker: fromPicker ? store.previewConnection : { false })
        reader.citeAdded = { [weak self, weak reader] next in
            guard let self else { return }
            guard panel.isVisible else { return }
            if next == .deliver { previewWindows.values.first { $0.reader === reader }?.close() }
            panel.makeKeyAndOrderFront(nil)
            panel.focusSearch()
        }
        if fromPicker {
            panel.companion = reader
            reader.pickerUpdates = store.$scene.map { $0?.number }.removeDuplicates().dropFirst()
                .sink { [weak reader] _ in reader?.refreshCitation() }
        }
        let preview = PreviewWindow(reader: reader) { [weak self] in
            self?.previewWindows.removeValue(forKey: identifier)
            self?.restoreAccessoryWhenPossible()
        }
        reader.didOpen = { [weak self, weak preview, key = key.recent] document in
            // A quote opens at the daemon's verified anchor. Reusing an existing
            // window would leave it at its old page, and the offer cannot be replayed.
            guard let self, let key else { return }
            if let preview, let existing = self.previewWindows.first(where: {
                $0.key != identifier && $0.value.reader.document?.matches(document) == true
            })?.value {
                existing.reuse(from: preview, fromPicker: fromPicker)
                if fromPicker { self.panel.companion = existing.reader }
            }
            self.recordPreview(key, document: document)
        }
        if let text { preview.open(beside: text) }
        previewWindows[identifier] = preview
        activateTitledWindow()
        preview.showWindow(nil)
    }

    private func recordPreview(_ requested: PreviewOpenRequest, document: PreviewDocumentInfo) {
        let existing = recentPreviews.first {
            $0.identity == document.identity || ($0.request.target == requested.target && $0.request.libraryFile == requested.libraryFile)
        }
        recentPreviews.removeAll { $0.id == existing?.id }
        recentPreviews.insert((existing?.id ?? UUID(), document.identity, requested, document.title), at: 0)
        recentPreviews = Array(recentPreviews.prefix(8))
        statusMenu.recentPreviews = recentPreviews.map { ($0.id, $0.title) }
        statusMenu.update()
    }

    private func choosePreview() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.pdf]
        activateTitledWindow()
        panel.begin { [weak self] result in
            if result == .OK, let url = panel.url { self?.showPreview(PreviewOpenRequest(target: .file(url))) }
            else { self?.restoreAccessoryWhenPossible() }
        }
    }

    private func activateTitledWindow() {
        if NSApp.activationPolicy() != .regular {
            previousApp = NSWorkspace.shared.frontmostApplication
            NSApp.setActivationPolicy(.regular)
        }
        NSApp.activate(ignoringOtherApps: true)
    }

    /// A titled Ibis window is open.
    private var ibisWindowOpen: Bool {
        NSApp.windows.contains { $0.isVisible && $0.styleMask.contains(.titled) }
    }

    private func restoreAccessoryWhenPossible() {
        guard NSApp.activationPolicy() == .regular, !ibisWindowOpen else { return }
        let front = NSApp.isActive
        NSApp.setActivationPolicy(.accessory)
        if front, !panel.isKeyWindow { previousApp?.activate(options: []) }
        previousApp = nil
    }

    private func addReference() {
        guard !updates.restarting else { return }
        if panel.pickerIsOpen { panel.dismiss() }
        showHome(section: .library)
        homeWindow?.store.openAddReference()
    }

    private func reloadLibrary() {
        guard !reloadingLibrary, !libraries.isReplacing else { return }
        if panel.pickerIsOpen {
            store.reload()
            return
        }
        let file = store.file
        let source = libraries.saved
        let connection = engine.separateConnection()
        reloadingLibrary = true
        Task {
            defer { reloadingLibrary = false }
            do {
                let refreshed = try await connection.openWhenRead(PickerOpenRequest(
                    app: nil, appRun: nil, choose: nil, editor: nil, file: file?.path, historyDocument: nil, identity: nil,
                    language: PickerWords.language, practice: nil, presentation: nil, reload: true, resume: false, site: nil,
                    summoned: false, vault: nil, writerToken: nil
                ))
                guard !panel.pickerIsOpen, !libraries.isReplacing,
                      store.file == file, libraries.saved == source else { return }
                menuState.opened(refreshed)
                statusMenu.update()
            } catch { NoticeHUD.shared.show(pickerError(error)) }
        }
    }

    @objc private func openHomeWindow() { showHome() }

    private func refreshChangedSettings() async {
        guard let saved = try? await aiSettingsEngine.readSettings(), !Task.isCancelled else { return }
        if !shortcuts.recording { shortcuts.restore(saved.shortcut, firstRun: saved.firstRun, keys: saved.keys) }
        libraries.read(saved)
        store.applySettings(saved)
        menuState.appliedSettings(saved)
        for preview in previewWindows.values { preview.reader.refreshCitation(); preview.reader.readKeys() }
        statusMenu.update()
        settingsWindow?.settingsChanged(saved)
        welcomeWindow?.settingsChanged(saved)
        systemActions.spotlight.refresh(using: systemActions, settingsChanged: true)
    }

    private func refreshStatus() async {
        systemActions.spotlight.refresh(using: systemActions)
        if case let .aiStatus(pausable, historyEnabled, lastRequest, paused, progress)? = try? await systemActions.call(.aiStatus) {
            guard !Task.isCancelled else { return }
            lastAiRequest = lastRequest.map { Date(timeIntervalSince1970: Double($0) / 1000) }
            canPauseAi = pausable
            menuState.confirmAiPause(paused)
            pdfIndexStatus = progress
            store.historyEnabled = historyEnabled
            if !historyEnabled { homeWindow?.store.hideHistory() }
            statusMenu.update()
        }
    }

    private func homeStore(libraryFile: URL?) -> HomeStore {
        let home = HomeStore(engine: engine.separateConnection(), libraryFile: libraryFile, openPicker: { [weak self] in
            self?.panel.chooseReferencesForHome()
        }, useLibrary: { [weak self] file in
            self?.useLibrary(.file(file), fromSettings: true)
        }, dropPDF: { [weak self] in _ = self?.panel.lookup($0) })
        home.startReferences = { [weak self] window in self?.startLibraryFile(in: window) }
        home.followSettings(of: store)
        home.quoteAction = quoteOffers.action
        home.openQuote = { [weak self] in self?.openQuote($0) }
        home.openPreview = { [weak self] item in
            self?.showPreview(PreviewOpenRequest(target: .item(item)))
        }
        return home
    }

    private func showHome(document: URL? = nil, references: [ItemRef] = [], section: HomeSection? = nil,
                          list: HomeLibraryListId? = nil, shareDraft: Bool = false, checkLibrary: Bool = false) {
        guard !updates.restarting else { return }
        let draft = store.citation.filter(\.added).map { $0.item }
        if checkLibrary {
            panel.stepAsideForLibraryCheck()
            activateTitledWindow()
        } else {
            activateAppWindow()
        }
        if homeWindow == nil {
            homeWindow = HomeWindow(store: homeStore(libraryFile: store.file), additions: aiAdditions) { [weak self] in
                self?.homeWindow = nil
                self?.panel.returnFromLibraryCheck()
            }
        }
        guard let window = homeWindow else { return }
        window.store.setDraft(draft)
        if checkLibrary { window.store.checkLibraryFromPicker() }
        if let list { window.store.show(list) }
        else if let section { window.store.select(section) }
        if shareDraft || !references.isEmpty { window.store.share(references, asDraft: shareDraft) }
        if let document { window.store.open(document) }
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
        NoticeHUD.shared.show(PickerWords.text(copied ? .versionCopied : .versionCopyFailed), kind: copied ? .copy : .info,
                              animate: store.smallSurprises)
    }

    /// One plain-text report to paste into a bug report: codes and counts,
    /// never titles, keys, paths or citations.
    @objc private func copyDiagnostics() {
        let facts = Diagnostics.facts(shortcutRegistered: shortcuts.active != nil && shortcuts.registrationIssue == nil,
                                      updates: updates.diagnostics)
        Task { [engine] in
            let copied = Diagnostics.copy(await engine.diagnostics(facts))
            NoticeHUD.shared.show(PickerWords.text(copied ? .diagnosticsCopied : .requestFailed), kind: copied ? .copy : .info)
        }
    }

    /// A citation's references joined a project's bibliography, or could not.
    private func projectChanged(undo: UndoOffer?, open: [ProjectOpenReference], notice: ProjectNotice?) {
        statusMenu.projectAppend = undo
        statusMenu.projectReferences = open
        guard let notice, notice.id > projectNotice else { return }
        projectNotice = notice.id
        NoticeHUD.shared.show(SettingsDeclaration.text("picker-project-notice"))
    }

    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter,
                                            didReceive response: UNNotificationResponse) async {
        guard response.actionIdentifier == UNNotificationDefaultActionIdentifier else { return }
        let identifier = response.notification.request.identifier
        await MainActor.run {
            switch identifier {
            case AppUpdates.notificationID: showSettings()
            case "delivery": summonPicker()
            default: break
            }
        }
    }

    @objc private func showSettings() {
        activateAppWindow()
        settings.show(.general)
    }

    /// Settings at the zotero.org page: the key and its libraries.
    private func showZoteroWeb() {
        guard !updates.restarting else { return }
        activateAppWindow()
        settings.show(.libraries, detail: .zoteroWeb)
    }

    private func openQuote(_ id: UUID) {
        guard !updates.restarting, let request = quoteOffers.take(id) else { return }
        showPreview(request)
    }

    private func runStatusAction(_ action: StatusItemMenu.Action) {
        switch action {
        case .open: toggle()
        case .searchFromScreen:
            guard !updates.restarting, !store.isDelivering, !panel.pickerIsOpen else { return }
            summonPicker()
            store.searchScreenOnOpen = true
        case .addReference: addReference()
        case .openHome: showHome()
        case .openPreview: choosePreview()
        case let .openQuote(id): openQuote(id)
        case let .recentPreview(id):
            if let recent = recentPreviews.first(where: { $0.id == id }) {
                showPreview(recent.request, title: recent.title)
            }
        case .verifyCitations: checkClipboardCitations()
        case .reviewAiAdditions: showHome(list: .addedByAi)
        case .shortcuts:
            activateAppWindow()
            settings.show(.general)
        case let .library(command, library):
            switch command {
            case .open:
                if let path = library.file {
                    NSWorkspace.shared.open(URL(fileURLWithPath: path))
                } else if let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: "org.zotero.zotero") {
                    NSWorkspace.shared.open(url)
                }
            case .reload: reloadLibrary()
            case .choose: chooseLibrary(missing: nil)
            case .locate:
                if let file = library.file { chooseLibrary(missing: URL(fileURLWithPath: file)) }
            case .allowFileAccess: NSWorkspace.shared.open(URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders")!)
            }
        case let .copyRecent(copy):
            let token = ibis_native_begin(false)
            Task {
                do {
                    let content = try await systemActions.citation(.recent(copy: copy))
                    if content.copy(using: token) { NoticeHUD.shared.show(PickerWords.text(.copied)) }
                } catch { NoticeHUD.shared.show(pickerError(error)) }
            }
        case let .undoProjectAppend(append):
            Task {
                do {
                    let result = try await engine.requestPickerProjectUndo(.init(language: PickerWords.language, undo: append.change))
                    NoticeHUD.shared.show(result.undone ? SettingsDeclaration.text("claim-addition-back")
                                                        : SettingsDeclaration.text("picker-project-notice"))
                } catch { NoticeHUD.shared.show(SettingsDeclaration.text("picker-project-notice")) }
            }
        case let .decideProject(request):
            // Adding answers with a notice of its own.
            Task {
                do {
                    if let query = try await engine.requestPickerProjectDecide(request).query {
                        _ = openFromSystem(.picker(query))
                    }
                } catch { NoticeHUD.shared.show(SettingsDeclaration.text("picker-project-notice")) }
            }
        case .allowPaste:
            PermissionHelper.shared.show(ifEnabled: menuState.paste?.enabled == true)
        case let .pausePaste(paused):
            Task {
                do {
                    let saved = try await engine.setPreference(.paste, .boolean(!paused))
                    menuState.appliedSettings(saved)
                    settingsWindow?.didSave(saved)
                    statusMenu.update()
                    // Resuming paste keeps an existing choice of selected apps.
                    if !paused && !ibis_native_paste_granted() { PermissionHelper.shared.show() }
                } catch { NoticeHUD.shared.show(pickerError(error)) }
            }
        case let .pauseAi(paused):
            Task {
                do {
                    let saved = try await engine.changeSettings(.pauseAi(paused: paused))
                    menuState.appliedSettings(saved)
                    settingsWindow?.didSave(saved)
                    statusMenu.update()
                } catch { NoticeHUD.shared.show(pickerError(error)) }
            }
        case .settings: showSettings()
        case let .help(item): runHelp(item)
        case let .update(action): updates.status?.performMenuEntry(action)
        case .quit: quit()
        }
    }

    private func checkClipboardCitations(_ command: PickerActionId = .verifyCitations) {
        guard !updates.restarting, !store.isDelivering, !panel.choosingLibrary else { return }
        let verification = CitationVerification(text: NSPasteboard.general.string(forType: .string) ?? "",
                                                file: store.file?.path, actions: systemActions,
                                                localSelection: command == .checkCopiedCitation)
        panel.showCitationVerification(verification)
    }

    @objc private func runHelpItem(_ sender: NSMenuItem) {
        guard let help = sender.representedObject as? HelpItem else { return }
        runHelp(help)
    }

    /// One Help item, as the engine declares Help for every system.
    private func runHelp(_ help: HelpItem) {
        let open = { (link: String?) in
            if let url = link.flatMap(URL.init(string:)) { NSWorkspace.shared.open(url) }
        }
        switch help.command {
        case .welcome: showWelcome()
        case .demo: showDemo()
        case .keyboardShortcuts:
            activateAppWindow()
            settings.show(.shortcuts)
        case let .whatsNew(url): open(url)
        case let .feedback(fallback, form):
            Task { [engine] in open((try? await engine.requestAppFeedback(.init(kind: form, osVersion: nil)).url) ?? fallback) }
        case .copyDiagnostics: copyDiagnostics()
        case .about: showAbout()
        }
    }

    @objc private func showAbout() {
        activateAppWindow()
        settings.show(.about)
    }

    private func item(_ title: String, action: Selector, key: String = "") -> NSMenuItem {
        let item = NSMenuItem(title: title, action: action, keyEquivalent: key)
        item.target = self
        return item
    }

    @objc private func toggle() { togglePicker(writerToken: nil) }

    private func togglePicker(writerToken: String?, shortcut: Bool = false) {
        guard !updates.restarting else { return }
        toggleCount += 1
        // While Welcome asks for a citation, the shortcut opens the isolated sample picker.
        if let welcomeWindow, welcomeWindow.answersShortcut {
            panel.summonPractice(welcomeWindow.setup)
            return
        }
        // In the Demo, the shortcut opens the demo's own picker over its document.
        if let demoWindow, demoWindow.answersShortcut {
            if panel.pickerIsOpen { panel.dismiss() }
            demoWindow.togglePicker()
            return
        }
        panel.shortcutPressed(writerToken: writerToken, shortcut: shortcut)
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
            // Without the Zotero app, zotero.org is still on offer beside a file.
            if let sources {
                offerLibrarySources(sources, in: window)
            } else {
                chooseLibraryFile(missing: nil, in: window, extensions: sources?.libraryExtensions)
            }
        }
    }

    /// The engine's Choose Library sheet, the same on every system.
    private func offerLibrarySources(_ sources: SettingsResult, in window: NSWindow?) {
        guard let sheet = sources.librarySources else {
            chooseLibraryFile(missing: nil, in: window, extensions: sources.libraryExtensions)
            return
        }
        let alert = NSAlert()
        alert.alertStyle = .informational
        alert.messageText = sheet.title
        alert.informativeText = sheet.hint
        alert.accessoryView = managerLine(sheet.manager)
        for source in sheet.sources { alert.addButton(withTitle: source.label) }
        alert.addButton(withTitle: sheet.cancel).keyEquivalent = "\u{1b}"
        let finished: (NSApplication.ModalResponse) -> Void = { [weak self] response in
            guard let self else { return }
            let index = response.rawValue - NSApplication.ModalResponse.alertFirstButtonReturn.rawValue
            guard sheet.sources.indices.contains(index) else {
                self.cancelLibraryChoice(in: window)
                return
            }
            self.useLibrarySource(sheet.sources[index].id, in: window, extensions: sources.libraryExtensions)
        }
        if let window {
            alert.beginSheetModal(for: window, completionHandler: finished)
        } else {
            activateTitledWindow()
            finished(alert.runModal())
        }
    }

    /// For someone who wants to collect and organize papers, which Ibis leaves to a reference manager.
    private func managerLine(_ manager: SettingsManagerLine) -> NSView {
        let view = NSHostingView(rootView: LibraryManagerLine(manager: manager).frame(width: 260))
        view.frame.size = view.fittingSize
        return view
    }

    private func useLibrarySource(_ source: SettingsLibrarySourceId, in window: NSWindow?, extensions: [String]? = nil) {
        switch source {
        case .previousZotero: useLibrary(.zotero(restoreNightly: true), fromSettings: window != nil)
        case .zotero: useLibrary(.zotero(restoreNightly: false), fromSettings: window != nil)
        case .zoteroWeb:
            panel.choosingLibrary = false
            showZoteroWeb()
        case .file: chooseLibraryFile(missing: nil, in: window, extensions: extensions)
        case .newFile: startLibraryFile(in: window)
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
        chooser.canChooseDirectories = true
        chooser.allowsMultipleSelection = false
        chooser.directoryURL = missing?.deletingLastPathComponent()
        // Settings and the welcome know the extensions once they have read.
        let windowExtensions = window != nil && window === welcomeWindow?.window
            ? welcomeWindow?.libraryExtensions : settingsWindow?.libraryExtensions
        let supported = extensions ?? (window == nil ? store.catalog?.libraryExtensions : windowExtensions) ?? []
        chooser.allowedContentTypes = UTType.fileTypes(for: supported)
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

    /// A new, empty .bib where the person says. The engine writes it and chooses it.
    private func startLibraryFile(in window: NSWindow?) {
        guard !updates.restarting else { return }
        panel.choosingLibrary = true
        Task { [self] in
            guard let name = try? await engine.discoverZotero().librarySources?.newFile,
                  window?.isVisible != false else {
                panel.choosingLibrary = false
                return
            }
            let chooser = NSSavePanel()
            chooser.offer(name, ext: "bib")
            let finished: (NSApplication.ModalResponse) -> Void = { [weak self] response in
                guard let self else { return }
                guard response == .OK, let file = chooser.url?.standardizedFileURL else {
                    self.cancelLibraryChoice(in: window)
                    return
                }
                self.useLibrary(.newFile(file), fromSettings: window != nil)
            }
            if let window {
                chooser.beginSheetModal(for: window, completionHandler: finished)
            } else {
                activateTitledWindow()
                chooser.begin(completionHandler: finished)
            }
        }
    }

    /// The engine validates a chosen source before saving it.
    private func useLibrary(_ choice: LibrarySources.Choice, fromSettings: Bool) {
        guard !updates.restarting else { return }
        panel.choosingLibrary = true
        store.libraryComing = true
        let wasOpen = panel.pickerIsOpen
        Task {
            defer {
                panel.choosingLibrary = false
                store.libraryComing = false
            }
            do {
                let saved = try await libraries.replace(with: choice, using: engine)
                menuState.appliedSettings(saved)
                statusMenu.update()
                store.useSavedLibrary()
                settingsWindow?.didSave(saved)
                welcomeWindow?.didSave(saved)
                systemActions.spotlight.refresh(using: systemActions, settingsChanged: true)
                if !fromSettings {
                    if panel.pickerIsOpen { panel.focusSearch() }
                    // Closed while the choice was being saved: it stays away.
                    else if !wasOpen { summonPicker() }
                }
            } catch {
                if !fromSettings {
                    if !panel.pickerIsOpen { summonPicker() }
                    store.reportLibraryChoice(libraries)
                }
            }
        }
    }

    @objc private func quit() {
        // AppKit can refuse to quit over a sheet before it asks the delegate, and says nothing.
        if !FormHold.shared.hold() { NSApp.terminate(nil) }
    }
}
