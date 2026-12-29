import SwiftUI
import CIbisNative
import Combine

@MainActor
final class CitationWindow: NSPanel, NSWindowDelegate, NSSearchFieldDelegate {
    let store: SceneDriver
    let chooseLibrary: (URL?) -> Void
    var openReader: ((PreviewOpenRequest) -> Void)?
    weak var companion: PreviewReader?
    var showShortcuts: (() -> Void)?
    var reviewAdditions: (() -> Void)?
    var openSettings: (() -> Void)?
    var openHome: (([ItemRef]) -> Void)?
    var choosingLibrary = false
    var checkingLibrary = false
    var pinned: (app: String, name: String, screen: NSScreen?)?
    private var placement: PickerPlacement
    private var placeTask: Task<Void, Never>?
    private var moving = false
    private let announcer = PickerAnnouncer()
    private var opening = false
    private var activation: AnyCancellable?
    private(set) var changedTarget = false
    private(set) var suspended = false
    private var lastSize: PickerSize?
    private var showingDetails = false
    private var closing: AnyCancellable?
    var pickerIsOpen: Bool { isVisible || opening }
    private(set) var word: AccessibilityWindow.WordDestination?
    private(set) var target: NSRunningApplication?
    let field = NSSearchField()
    private let menuSearch = NSSearchField()
    private let bodyView: NSHostingView<SceneBody>
    override var canBecomeKey: Bool { true }
    private var interpreting: NSEvent?
    var composing: Bool {
        (firstResponder as? NSTextView)?.hasMarkedText() == true ||
            (field.currentEditor() as? NSTextView)?.hasMarkedText() == true
    }

    init(store: SceneDriver, chooseLibrary: @escaping (URL?) -> Void, defaults: PreferenceStore) {
        placement = PickerPlacement(defaults: defaults)
        self.store = store
        self.chooseLibrary = chooseLibrary
        bodyView = NSHostingView(rootView: SceneBody(driver: store))
        super.init(contentRect: NSRect(x: 0, y: 0, width: 640, height: 520),
                   styleMask: [.nonactivatingPanel, .titled, .fullSizeContentView, .resizable], backing: .buffered, defer: false)
        store.window = self
        delegate = self
        level = .floating
        isReleasedWhenClosed = false
        hidesOnDeactivate = false
        title = PickerWords.text(.panel)
        field.setAccessibilityLabel(PickerWords.text(.search))
        titleVisibility = .hidden
        titlebarAppearsTransparent = true
        isMovableByWindowBackground = true
        minSize = NSSize(width: 480, height: 320)
        let stack = NSStackView(views: [field, menuSearch, bodyView])
        stack.orientation = .vertical
        stack.alignment = .width
        stack.distribution = .fill
        stack.edgeInsets = NSEdgeInsets(
            top: DesignTokens.gapPage, left: DesignTokens.gapSection,
            bottom: DesignTokens.gapSection, right: DesignTokens.gapSection
        )
        for search in [field, menuSearch] {
            search.controlSize = .large
            search.delegate = self
            search.sendsSearchStringImmediately = true
        }
        menuSearch.isHidden = true
        // Results and the citation scroll inside the space left by the search fields.
        // Their changing ideal size must not resize the hosting view.
        bodyView.sizingOptions = []
        bodyView.widthAnchor.constraint(equalTo: field.widthAnchor).isActive = true
        bodyView.setContentHuggingPriority(.defaultLow, for: .vertical)
        bodyView.setContentCompressionResistancePriority(.defaultLow, for: .vertical)
        contentView = stack
        initialFirstResponder = field
        center()
        closing = NotificationCenter.default.publisher(for: NSWindow.willCloseNotification)
            .sink { [weak self] _ in
                Task { @MainActor [weak self] in
                    guard let self, suspended, isVisible, !changedTarget, !store.isDelivering,
                          !NSApp.windows.contains(where: { $0 !== self && $0.isVisible && $0.canBecomeMain }) else { return }
                    target?.activate()
                }
            }
        activation = NSWorkspace.shared.notificationCenter.publisher(for: NSWorkspace.didActivateApplicationNotification)
            .sink { [weak self] note in
                guard let app = note.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication else { return }
                let pid = app.processIdentifier
                Task { @MainActor [weak self] in self?.activated(pid) }
            }
    }

    func summon(takeFocus: Bool = true, writerToken: String? = nil, shortcut: Bool = false,
                choose: PickerChoose? = nil, practice: PickerPracticeOpenRequest? = nil, editor: String? = nil, essay: NSRunningApplication? = nil) {
        guard !store.isDelivering else { return }
        placeTask?.cancel()
        announcer.cancel()
        companion = nil
        opening = true
        changedTarget = false
        suspended = false
        lastSize = nil
        target = NSWorkspace.shared.frontmostApplication.flatMap { app in
            guard editor == nil, practice == nil, pinned == nil, choose == nil,
                  app.processIdentifier != ProcessInfo.processInfo.processIdentifier,
                  app.bundleIdentifier != "com.apple.loginwindow" else { return nil }
            return app
        }
        if let essay, target != essay { opening = false; return }
        word?.stopReading()
        word = target.flatMap { AccessibilityWindow.WordDestination($0) }
        if let word { store.engine.readAhead(word) }
        assign("", selected: false)
        store.open(app: target, name: pinned?.name ?? target?.localizedName, choose: choose,
                   practice: practice, writer: writerToken, editor: editor)
    }

    private func activated(_ pid: pid_t) {
        guard pickerIsOpen, let target, !changedTarget else { return }
        let own = pid == ProcessInfo.processInfo.processIdentifier
        changedTarget = !own && pid != target.processIdentifier
        guard changedTarget || suspended != own else { return }
        suspended = own
        if let scene = store.scene { updateTarget(scene) }
    }

    private func updateTarget(_ scene: PickerScene) {
        guard let target else { return }
        if changedTarget || suspended {
            store.press(.front(copy: .targetChanged, pasteReady: false), on: scene)
        } else {
            let decision = NativeDelivery.decision(expected: target.processIdentifier, enabled: true)
            store.press(.front(copy: decision.copyReason, pasteReady: decision == .pasteSent), on: scene)
        }
    }

    func present() {
        guard opening else { return }
        opening = false
        if target == nil { NSApp.activate(ignoringOtherApps: true) }
        makeKeyAndOrderFront(nil)
        focusSearch()
    }

    func place(reset: Bool) {
        guard let display = pinned?.screen ?? PickerPlacement.targetScreen(for: target) ?? screen ?? NSScreen.main else { return }
        let area = PickerPlacement.Display(display, visible: display.visibleFrame)
        if reset { placement.reset(on: area) }
        let writing = store.pickerPlacement == .sentence ? PickerPlacement.writing(in: target) : nil
        placement.open(on: area, placement: store.pickerPlacement, restore: !reset, writing: writing)
        guard let request = placement.request(size: store.scene?.size ?? .standard) else { return }
        placeTask?.cancel()
        placeTask = Task { [weak self] in
            guard let result = try? await self?.store.engine.requestPickerPlace(request),
                  !Task.isCancelled, let self else { return }
            setFrame(result.frame.rect, display: true)
        }
    }

    func windowWillMove(_ notification: Notification) {
        moving = true
        placeTask?.cancel()
    }

    func windowDidMove(_ notification: Notification) {
        guard moving, let screen else { return }
        moving = false
        placement.remember(frame, on: .init(screen, visible: screen.visibleFrame))
    }

    func windowWillStartLiveResize(_ notification: Notification) { placeTask?.cancel() }
    func windowDidEndLiveResize(_ notification: Notification) {
        guard let screen else { return }
        placement.saveSize(frame.size, on: .init(screen, visible: screen.visibleFrame))
    }

    func shortcutPressed(writerToken: String?, shortcut: Bool) {
        if isKeyWindow { dismiss() } else { summon(writerToken: writerToken, shortcut: shortcut) }
    }

    func summonFromSystem<Result>(_ prepare: () -> Result) -> Result {
        if !pickerIsOpen { summon() }
        return prepare()
    }

    func lookup(_ text: String) -> Bool {
        guard !store.isDelivering else { return false }
        summonFromSystem { store.type(text) }
        return true
    }

    func chooseReferencesForHome() { summon(choose: .many) }
    func summonPractice(_ setup: WelcomeSetup) {
        summon(practice: PickerPracticeOpenRequest(language: PickerWords.language, output: setup.output, words: setup.practiceWords))
    }

    func stepAsideForLibraryCheck() { checkingLibrary = true; orderOut(nil) }
    @discardableResult func returnFromLibraryCheck() -> Bool {
        guard checkingLibrary else { return false }
        checkingLibrary = false
        makeKeyAndOrderFront(nil)
        return true
    }

    func dismiss(forDelivery: Bool = false) {
        opening = false
        companion = nil
        placeTask?.cancel()
        announcer.cancel()
        if !forDelivery, let scene = store.scene { store.press(.leave, on: scene) }
        orderOut(nil)
        if !store.isDelivering { ibis_native_cancel() }
        word?.stopReading()
    }

    func windowDidResignKey(_ notification: Notification) {
        if let companion {
            // Becoming key and resigning key are two notifications. Let the
            // reader finish taking focus before deciding to close the picker.
            let opening = store.openingGeneration
            Task { @MainActor [weak self] in
                guard let self, opening == store.openingGeneration, !isKeyWindow,
                      (NSApp.keyWindow as? PreviewNativeWindow)?.reader !== companion else { return }
                dismissAfterResigning()
            }
        } else { dismissAfterResigning() }
    }

    private func dismissAfterResigning() {
        if isVisible, !store.handingOver, !checkingLibrary, !choosingLibrary,
           attachedSheet == nil, store.scene?.stays == true, target != nil {
            changedTarget = true
            if let scene = store.scene { updateTarget(scene) }
        }
        if isVisible, !store.isDelivering, !checkingLibrary, !choosingLibrary,
           store.scene?.stays != true, attachedSheet == nil { dismiss() }
    }

    func focusSearch() { makeFirstResponder(menuSearch.isHidden ? field : menuSearch) }
    func refuse(_ text: String) { NoticeHUD.shared.show(text) }
    func assign(_ text: String, selected: Bool) {
        field.stringValue = text
        if selected { field.selectText(nil) }
    }

    func acceptsMenuChoice(_ scene: PickerScene) -> Bool {
        guard case let .menu(_, filter, _, _, _, _) = scene.panel else { return true }
        return !composing && menuSearch.stringValue.utf8.elementsEqual(filter.utf8)
    }

    func draw(_ scene: PickerScene) {
        if lastSize == nil && (changedTarget || suspended) { updateTarget(scene) }
        if lastSize != scene.size {
            lastSize = scene.size
            place(reset: false)
        }
        announcer.update(scene.announcement, query: field.stringValue) { [weak store] in $0.post(in: store) }
        let font = PickerScale(store.textSize).searchFont
        field.font = font
        menuSearch.font = font
        field.placeholderString = scene.field.prompt
        if case .details = scene.panel {
            showingDetails = true
        } else if showingDetails {
            showingDetails = false
            focusSearch()
        }
        if case let .menu(_, filter, _, _, _, title) = scene.panel {
            if menuSearch.isHidden || menuSearch.placeholderString != title {
                menuSearch.stringValue = filter
                menuSearch.isHidden = false
                focusSearch()
            }
            menuSearch.placeholderString = title
            menuSearch.setAccessibilityLabel(title)
        } else if !menuSearch.isHidden {
            menuSearch.isHidden = true
            focusSearch()
        }
        if let message = scene.says.first?.outside, !isVisible { NoticeHUD.shared.show(message) }
    }

    func controlTextDidChange(_ notification: Notification) {
        if composing {
            if let scene = store.scene { store.press(.composing, on: scene) }
        } else if notification.object as? NSSearchField === menuSearch {
            if let scene = store.scene { store.press(.filter(text: menuSearch.stringValue), on: scene) }
        } else { store.type(field.stringValue) }
    }

    override func sendEvent(_ event: NSEvent) {
        guard event.type == .keyDown, let scene = store.scene else { return super.sendEvent(event) }
        if composing {
            store.press(.composing, on: scene)
            return super.sendEvent(event)
        }
        // Let the input context consume a commit or cancellation, including
        // dead keys whose pending text AppKit has not marked yet.
        if [36, 76, 53].contains(event.keyCode), let editor = firstResponder as? NSTextView,
           editor === field.currentEditor() || editor === menuSearch.currentEditor() {
            interpreting = event
            defer { interpreting = nil }
            super.sendEvent(event)
        } else if !handle(event, scene) {
            // A button can have keyboard focus after Tab. Give typing back
            // to Search before AppKit interprets the key, including its first letter.
            if scene.panel == nil, field.currentEditor() == nil, !(firstResponder is NSTextView),
               event.modifierFlags.intersection([.command, .control, .function]).isEmpty,
               let text = event.characters, !text.isEmpty,
               text.rangeOfCharacter(from: .controlCharacters.union(.whitespacesAndNewlines)) == nil {
                focusSearch()
            }
            super.sendEvent(event)
        }
    }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy command: Selector) -> Bool {
        guard let event = interpreting, let scene = store.scene,
              Self.pickerCommand(command, marked: textView.hasMarkedText()) else { return false }
        interpreting = nil
        return handle(event, scene)
    }

    static func pickerCommand(_ command: Selector, marked: Bool) -> Bool {
        !marked && ["insertNewline:", "insertNewlineIgnoringFieldEditor:", "insertLineBreak:", "cancelOperation:"]
            .contains(NSStringFromSelector(command))
    }

    private func handle(_ event: NSEvent, _ scene: PickerScene) -> Bool {
        let flags = event.modifierFlags.intersection([.control, .command, .shift, .option])
        let key = event.keyCode == 76 ? "\r" : event.shortcutCharacter?.lowercased()
        var touch: PickerTouch?
        if event.keyCode == 53 {
            guard !event.isARepeat else { return true }
            touch = .button(id: "escape", on: nil)
        } else if case let .menu(_, _, groups, marked, _, _) = scene.panel {
            guard acceptsMenuChoice(scene) else { return [36, 76, 125, 126].contains(event.keyCode) }
            let options = groups.flatMap(\.buttons).filter { id in
                scene.buttons.contains { $0.id == id && $0.off == nil }
            }
            if flags.isEmpty, [36, 76].contains(event.keyCode), let marked, options.contains(marked) { touch = .button(id: marked, on: nil) }
            if [125, 126].contains(event.keyCode), !options.isEmpty {
                let index = options.firstIndex(of: marked ?? "") ?? 0
                let next = min(options.count - 1, max(0, index + (event.keyCode == 125 ? 1 : -1)))
                touch = .mark(id: options[next])
            }
        } else {
            let search = scene.panel == nil && field.currentEditor() != nil
            if search, flags.isEmpty, [125, 126, 116, 121].contains(event.keyCode) {
                let steps: Int64 = [116, 121].contains(event.keyCode) ? 10 : 1
                touch = .move(steps: [125, 121].contains(event.keyCode) ? steps : -steps)
            } else if search, flags.isEmpty, event.keyCode == 51, field.stringValue.isEmpty {
                touch = .backspace
            } else if let button = scene.buttons.first(where: {
                $0.off == nil && $0.keys.contains { PickerActionKey($0)?.matches(key, modifiers: flags) == true }
            }) {
                guard !event.isARepeat || button.repeats else { return true }
                touch = .button(id: button.id, on: nil)
            }
        }
        guard let touch else { return false }
        if !event.isARepeat || ![36, 76].contains(event.keyCode) { store.press(touch, on: scene) }
        return true
    }

    func showCitationVerification(_ model: CitationVerification) {
        if !pickerIsOpen { summon() }
        let sheet = NSWindow(contentViewController: NSHostingController(rootView:
            CitationVerificationView(model: model, maxHeight: 460) { [weak self] in
                if let self, let sheet = attachedSheet { endSheet(sheet) }
            }))
        beginSheet(sheet)
    }
}
