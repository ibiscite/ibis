import SwiftUI
import Quartz
import CIbisNative
import Combine

@MainActor
final class CitationWindow: NSPanel, NSWindowDelegate, NSSearchFieldDelegate {
    let store: SceneDriver
    let chooseLibrary: (URL?) -> Void
    var openReader: ((PreviewOpenRequest) -> Void)?
    weak var companion: PreviewReader?
    func showShortcuts() -> Bool {
        guard let groups = store.scene?.shortcuts, !groups.isEmpty, isVisible, attachedSheet == nil else { return false }
        let controller = NSHostingController(rootView: PickerHelp(groups: groups) { [weak self] in
            if let self, let sheet = self.attachedSheet { self.endSheet(sheet) }
        })
        let sheet = NSWindow(contentViewController: controller)
        sheet.title = PickerWords.text(.shortcuts)
        beginSheet(sheet)
        return true
    }

    private var menuDrawing: (PickerScene, UInt64)?

    private func showRowMenu(_ scene: PickerScene) {
        guard let row = scene.marked, let place = scene.rowMenus.first(where: { $0.rows.contains(row) }) else { return }
        let menu = NSMenu()
        for group in place.groups {
            if let label = group.label { menu.addItem(.sectionHeader(title: label)) }
            for id in group.buttons {
                guard let spec = scene.buttons.first(where: { $0.id == id }) else { continue }
                let item = menu.addItem(withTitle: spec.label, action: #selector(chooseRowCommand(_:)), keyEquivalent: "")
                item.target = self
                item.representedObject = id
                item.isEnabled = spec.off == nil
            }
        }
        menu.autoenablesItems = false
        menuDrawing = (scene, row)
        defer { menuDrawing = nil }
        menu.popUp(positioning: nil, at: NSPoint(x: field.bounds.minX, y: field.bounds.maxY), in: field)
    }

    @objc private func chooseRowCommand(_ item: NSMenuItem) {
        guard let (drawing, row) = menuDrawing, let id = item.representedObject as? String else { return }
        store.press(.button(id: id, on: .row(row: row)), on: drawing)
    }
    var reviewAdditions: (() -> Void)?
    var openSettings: (() -> Void)?
    var openHome: (([ItemRef]) -> Void)?
    var shareDraft: (([ItemRef]) -> Bool)?
    let sharing = FileSharingPicker()
    private let quickLook = QuickLookPDF()
    private weak var quickLookPanel: QLPreviewPanel?
    var snipping = false

    func showQuickLook(_ files: [PickerPdf]) -> Bool {
        guard isVisible, quickLook.setFiles(files.map(\.uri)), let panel = QLPreviewPanel.shared() else { return false }
        quickLookPanel = panel
        panel.updateController()
        panel.reloadData()
        panel.currentPreviewItemIndex = 0
        panel.makeKeyAndOrderFront(self)
        return panel.isVisible && panel.dataSource === quickLook
    }

    override func acceptsPreviewPanelControl(_ panel: QLPreviewPanel!) -> Bool { quickLook.hasFiles }
    override func beginPreviewPanelControl(_ panel: QLPreviewPanel!) { panel.dataSource = quickLook }
    override func endPreviewPanelControl(_ panel: QLPreviewPanel!) {
        panel.dataSource = nil
        quickLookPanel = nil
    }

    var choosingLibrary = false
    var checkingLibrary = false
    var pinned: (app: String, name: String, screen: NSScreen?)?
    private var placement: PickerPlacement
    private var placeTask: Task<Void, Never>?
    private var moving = false
    private let announcer = PickerAnnouncer()
    private var opening = false
    private var focus = TargetFocus()
    private var activation: AnyCancellable?
    private var outsidePress: Any?
    private var wordFocus = WordFocus()
    var changedTarget: Bool { focus.changed }
    var suspended: Bool { focus.suspended }
    private var lastSize: PickerSize?
    private var resultsHeight: CGFloat?
    private var closing: AnyCancellable?
    private var screens: AnyCancellable?
    var pickerIsOpen: Bool { isVisible || opening }
    private(set) var word: AccessibilityWindow.WordDestination?
    private(set) var target: NSRunningApplication?
    let field = NSSearchField()
    private let menuSearch = NSSearchField()
    let libraryButton = NSButton()
    private var menuReturn = MenuReturn()
    private let search = NSStackView()
    private let glyph = NSHostingView(rootView: SearchGlyph())
    private var glyphBaseline: NSLayoutConstraint?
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
        super.init(contentRect: NSRect(origin: .zero, size: LayoutTokens.pickerFrame(store.pickerSize)),
                   styleMask: [.borderless, .nonactivatingPanel, .resizable], backing: .buffered, defer: false)
        store.window = self
        delegate = self
        level = .floating
        isReleasedWhenClosed = false
        hidesOnDeactivate = false
        title = PickerWords.text(.panel)
        field.setAccessibilityLabel(PickerWords.text(.search))
        setAccessibilityLabel(title)
        isFloatingPanel = true
        isOpaque = false
        backgroundColor = .clear
        hasShadow = true
        becomesKeyOnlyIfNeeded = false
        acceptsMouseMovedEvents = true
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        isExcludedFromWindowsMenu = true
        isMovableByWindowBackground = true
        search.addArrangedSubview(field)
        search.addArrangedSubview(menuSearch)
        libraryButton.isBordered = false
        libraryButton.imagePosition = .imageOnly
        libraryButton.target = self
        libraryButton.action = #selector(openLibraryChooser)
        libraryButton.isHidden = true
        // Keep Search and its clear button still when the chooser disappears as you type.
        let slot = NSStackView(views: [libraryButton])
        slot.widthAnchor.constraint(equalToConstant: DesignTokens.control).isActive = true
        search.addArrangedSubview(slot)
        search.alignment = .centerY
        search.addSubview(glyph)
        glyph.translatesAutoresizingMaskIntoConstraints = false
        glyph.leadingAnchor.constraint(equalTo: search.leadingAnchor).isActive = true
        let stack = NSStackView(views: [search, bodyView])
        stack.orientation = .vertical
        stack.alignment = .width
        stack.spacing = DesignTokens.gapGroup
        stack.edgeInsets = NSEdgeInsets(
            top: DesignTokens.gapSection, left: DesignTokens.gapRelated,
            bottom: DesignTokens.gapGroup, right: DesignTokens.gapRelated
        )
        for search in [field, menuSearch] {
            // The whole panel is the search, so the field has no box or ring of its own.
            search.isBezeled = false
            search.isBordered = false
            search.drawsBackground = false
            search.focusRingType = .none
            (search.cell as? NSSearchFieldCell)?.searchButtonCell = nil
            search.controlSize = .large
            search.setContentHuggingPriority(.required, for: .vertical)
            search.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
            search.delegate = self
            search.sendsSearchStringImmediately = true
        }
        menuSearch.isHidden = true
        // Results and the citation scroll inside the space left by the search fields.
        // Their changing ideal size must not resize the hosting view.
        bodyView.sizingOptions = []
        // Search leaves the stack while editing. Keep the shelf pinned to the window.
        bodyView.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -2 * DesignTokens.gapRelated).isActive = true
        bodyView.setContentHuggingPriority(.defaultLow, for: .vertical)
        bodyView.setContentCompressionResistancePriority(.defaultLow, for: .vertical)
        contentView = FloatingSurface(content: stack)
        initialFirstResponder = field
        center()
        closing = NotificationCenter.default.publisher(for: NSWindow.willCloseNotification)
            .sink { [weak self] _ in
                let received = ContinuousClock.now
                Task { @MainActor [weak self] in
                    guard let self, received >= focus.openedAt, suspended, isVisible, !changedTarget, !store.isDelivering,
                          !NSApp.windows.contains(where: { $0 !== self && $0.isVisible && $0.canBecomeMain }) else { return }
                    target?.activate()
                }
            }
        screens = NotificationCenter.default.publisher(for: NSApplication.didChangeScreenParametersNotification)
            .sink { [weak self] _ in self?.screensChanged() }
        activation = NSWorkspace.shared.notificationCenter.publisher(for: NSWorkspace.didActivateApplicationNotification)
            .sink { [weak self] note in
                guard let app = note.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication else { return }
                let pid = app.processIdentifier
                let received = ContinuousClock.now
                Task { @MainActor [weak self] in self?.activated(pid, at: received) }
            }
    }

    func summon(takeFocus: Bool = true, writerToken: String? = nil, shortcut: Bool = false,
                choose: PickerChoose? = nil, practice: PickerPracticeOpenRequest? = nil, editor: String? = nil, essay: NSRunningApplication? = nil) {
        guard !store.isDelivering, !snipping else { return }
        placeTask?.cancel()
        announcer.cancel()
        companion = nil
        opening = true
        focus = TargetFocus()
        lastSize = nil
        minSize = NSSize(width: 480, height: 320)
        resultsHeight = nil
        target = NSWorkspace.shared.frontmostApplication.flatMap { app in
            guard editor == nil, practice == nil, pinned == nil, choose == nil,
                  app.processIdentifier != ProcessInfo.processInfo.processIdentifier,
                  app.bundleIdentifier != "com.apple.loginwindow" else { return nil }
            return app
        }
        if let essay, target != essay { opening = false; return }
        word?.stopReading()
        // capture_front deliberately keeps the previous native target
        // while an Ibis window is key. Release it before either reader
        // asks Word which document is in front.
        if target?.bundleIdentifier?.lowercased() == "com.microsoft.word" {
            menuReturn.cancel()
            if isVisible || isKeyWindow { orderOut(nil) }
        }
        wordFocus = WordFocus()
        word = target.flatMap { AccessibilityWindow.WordDestination($0) }
        if let word { store.engine.readAhead(word) }
        assign("", selected: false)
        store.open(app: target, name: pinned?.name ?? target?.localizedName, choose: choose,
                   practice: practice, writer: writerToken, editor: editor)
    }

    // A notification can wait on the main actor while a new shortcut opens the
    // picker. A genuine switch after that shortcut still rules out insertion.
    struct TargetFocus {
        let openedAt = ContinuousClock.now
        var changed = false
        private(set) var suspended = false

        mutating func activated(_ pid: pid_t, at received: ContinuousClock.Instant, target: pid_t, ibis: pid_t) -> Bool {
            guard received >= openedAt, !changed else { return false }
            let own = pid == ibis
            changed = !own && pid != target
            guard changed || suspended != own else { return false }
            suspended = own
            return true
        }
    }

    private func activated(_ pid: pid_t, at received: ContinuousClock.Instant) {
        guard pickerIsOpen, let target,
              focus.activated(pid, at: received, target: target.processIdentifier,
                              ibis: ProcessInfo.processInfo.processIdentifier) else { return }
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

    func present() async {
        guard opening else { return }
        // Apply the saved display and size before the first visible frame.
        let generation = store.openingGeneration
        place(reset: false)
        await placeTask?.value
        guard opening, generation == store.openingGeneration else { return }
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
        settle()
    }

    /// A display unplugged or rearranged takes the open picker along.
    private func screensChanged() {
        guard isVisible else { return }
        placement.screensChanged(NSScreen.screens.map { .init($0, visible: $0.visibleFrame) })
        settle()
    }

    private func settle() {
        guard let request = placement.request(size: store.scene?.size ?? store.pickerSize) else { return }
        placeTask?.cancel()
        placeTask = Task { [weak self] in
            guard let result = try? await self?.store.engine.requestPickerPlace(request),
                  !Task.isCancelled, let self else { return }
            setFrame(result.frame.rect, display: true)
        }
    }

    // Shrink only after Add clears the results. A new query restores the user's
    // working height without moving Search or resizing for each keystroke.
    func fitShelf(_ bodyHeight: CGFloat?) {
        guard !inLiveResize, bodyHeight != nil || resultsHeight != nil else { return }
        let full = resultsHeight ?? frame.height
        let chrome = search.frame.height + DesignTokens.gapSection + 2 * DesignTokens.gapGroup
        let height = bodyHeight.map { min(full, ceil($0 + chrome)) } ?? full
        resultsHeight = bodyHeight == nil ? nil : full
        minSize.height = min(height, 320)
        guard frame.height != height else { return }
        let top = min(frame.maxY, screen?.visibleFrame.maxY ?? frame.maxY)
        let bottom = max(top - height, screen?.visibleFrame.minY ?? top - height)
        setFrame(NSRect(x: frame.minX, y: bottom, width: frame.width, height: height), display: true)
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
        let size = CGSize(width: frame.width, height: resultsHeight ?? frame.height)
        placement.saveSize(size, on: .init(screen, visible: screen.visibleFrame))
    }

    struct WordFocus {
        var interrupted = false

        func summon(key: Bool) -> Bool { !key || interrupted }

        func becameKey(_ baseline: () -> Void) {
            if interrupted { baseline() }
        }
    }

    private var needsNewPlace: Bool {
        guard attachedSheet == nil else { return false }
        if NSWorkspace.shared.frontmostApplication?.bundleIdentifier?.lowercased() == "com.microsoft.word" {
            return wordFocus.summon(key: isKeyWindow)
        }
        return isVisible && !opening && !isKeyWindow && target?.isActive == true
    }

    /// The picker shows after Word's first answer. Pressing again meanwhile
    /// must not start over, or it never shows. The reader gives up after 15 seconds.
    static func stillOpening(_ opening: Bool, for waited: Duration, sameApp: Bool) -> Bool {
        opening && sameApp && waited < .seconds(15)
    }

    private var stillOpening: Bool {
        Self.stillOpening(opening, for: focus.openedAt.duration(to: .now),
                          sameApp: target != nil && target == NSWorkspace.shared.frontmostApplication)
    }

    func shortcutPressed(writerToken: String?, shortcut: Bool) {
        // The helper can still be finishing after the picker stopped waiting.
        if shortcut && (WordPane.writing || (word != nil && store.isDelivering)) {
            NoticeHUD.shared.show(PickerWords.text(.waitingForWord))
            return
        }
        if stillOpening && writerToken == nil { return }
        if isKeyWindow && !needsNewPlace && writerToken == nil { dismiss() }
        else { summon(writerToken: writerToken, shortcut: shortcut) }
    }

    func summonFromSystem(_ query: String?) {
        if !pickerIsOpen || needsNewPlace && !stillOpening { summon() }
        else if query == nil, isKeyWindow { focusSearch() }
        if let query { store.type(query) }
    }

    func lookup(_ text: String) -> Bool {
        guard !store.isDelivering else { return false }
        summonFromSystem(text)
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
        menuReturn.cancel()
        quickLookPanel?.orderOut(nil)
        opening = false
        companion = nil
        placeTask?.cancel()
        announcer.cancel()
        if !forDelivery, let scene = store.scene { store.press(.leave, on: scene) }
        orderOut(nil)
        if !store.isDelivering { ibis_native_cancel() }
        word?.stopReading()
    }

    func windowDidBecomeKey(_ notification: Notification) {
        bodyView.rootView.active = true
        guard let word else { return }
        wordFocus.becameKey { word.baseline() }
        // A click in Word need not take key status from a nonactivating panel.
        outsidePress = NSEvent.addGlobalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown, .otherMouseDown]) { [weak self] _ in
            guard let self, isKeyWindow, isVisible, !store.isDelivering else { return }
            wordFocus.interrupted = true
            word.baseline()
        }
    }

    func windowDidResignKey(_ notification: Notification) {
        if let outsidePress { NSEvent.removeMonitor(outsidePress); self.outsidePress = nil }
        wordFocus.interrupted = true
        menuReturn.cancel()
        bodyView.rootView.active = false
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
        store.numbering = false
        guard !opening, !snipping, quickLookPanel == nil else { return }
        if isVisible, !store.handingOver, !checkingLibrary, !choosingLibrary,
           attachedSheet == nil, store.scene?.stays == true, target != nil, word == nil {
            focus.changed = true
            if let scene = store.scene { updateTarget(scene) }
        }
        if isVisible, !store.isDelivering, !checkingLibrary, !choosingLibrary,
           store.scene?.stays != true, attachedSheet == nil { dismiss() }
    }

    private var activeSearch: NSSearchField { menuSearch.isHidden ? field : menuSearch }

    func focusSearch() {
        if !search.isHidden { makeFirstResponder(activeSearch) }
    }
    func refuse(_ text: String) { NoticeHUD.shared.show(text) }
    func assign(_ text: String, selected: Bool) {
        field.stringValue = text
        if selected { field.selectText(nil) }
    }

    @objc private func openLibraryChooser() {
        guard let scene = store.scene, scene.panel == nil, field.stringValue.isEmpty,
              let button = scene.buttons.first(where: { $0.id == "cmd-ChooseLibrary" && $0.off == nil }) else { return }
        store.click(button.id, in: scene)
    }

    func acceptsMenuChoice(_ scene: PickerScene) -> Bool {
        guard case let .menu(_, filter, _, _, _, _) = scene.panel else { return true }
        return !composing && menuSearch.stringValue.utf8.elementsEqual(filter.utf8)
    }

    func draw(_ scene: PickerScene) {
        if lastSize == nil && (changedTarget || suspended) { updateTarget(scene) }
        if (lastSize ?? store.pickerSize) != scene.size { place(reset: false) }
        lastSize = scene.size
        announcer.update(scene.announcement, query: field.stringValue, fieldIsCurrent: store.fieldIsCurrent) {
            [weak store] in $0.post(in: store)
        }
        let scale = PickerScale(store.textSize)
        let font = scale.searchFont
        field.font = font
        menuSearch.font = font
        field.setSearchPrompt(scene.field.prompt)
        let wasEditing = search.isHidden
        if case .details = scene.panel { search.isHidden = true }
        else { search.isHidden = false }
        if search.isHidden {
            field.isHidden = true
            menuSearch.isHidden = true
        } else if case let .menu(_, filter, _, _, _, title) = scene.panel {
            if menuSearch.isHidden || menuSearch.placeholderAttributedString?.string != title {
                menuSearch.stringValue = filter
                field.isHidden = true
                menuSearch.isHidden = false
                focusSearch()
            }
            menuSearch.setSearchPrompt(title)
            menuSearch.setAccessibilityLabel(title)
        } else if !menuSearch.isHidden || wasEditing {
            field.isHidden = false
            menuSearch.isHidden = true
            if !wasEditing || !store.referencesExpanded { focusSearch() }
        }
        let active = activeSearch
        if scene.panel == nil, field.stringValue.isEmpty,
           let button = scene.buttons.first(where: { $0.id == "cmd-ChooseLibrary" }), let symbol = button.symbol {
            libraryButton.image = NSImage(systemSymbolName: symbol, accessibilityDescription: button.label)
            libraryButton.setAccessibilityLabel(button.label)
            libraryButton.toolTip = [scene.library, button.off ?? button.label, PickerActionKey(button.keys.first)?.glyph]
                .compactMap { $0 }.joined(separator: "  ")
            libraryButton.isEnabled = button.off == nil
            libraryButton.isHidden = false
        } else { libraryButton.isHidden = true }
        let icon = store.catalog?.searchIcon ?? .bird
        search.edgeInsets = NSEdgeInsets(top: 0, left: scale.titleInset, bottom: 0, right: scale.rowPadding)
        glyph.rootView = SearchGlyph(icon: icon, scale: scale)
        if glyphBaseline?.secondItem !== active {
            glyphBaseline?.isActive = false
            glyphBaseline = glyph.centerYAnchor.constraint(equalTo: active.firstBaselineAnchor)
            glyphBaseline?.isActive = true
        }
        glyphBaseline?.constant = -font.capHeight / 2
        if let press = menuReturn.drawn(scene, generation: store.openingGeneration, text: menuSearch.stringValue,
                                        composing: composing) {
            store.send(press)
        }
        if let message = scene.says.first?.outside, !isVisible { NoticeHUD.shared.show(message) }
    }

    func controlTextDidChange(_ notification: Notification) {
        menuReturn.cancel()
        if !field.stringValue.isEmpty { libraryButton.isHidden = true }
        if composing {
            if let scene = store.scene { store.press(.composing, on: scene) }
        } else if notification.object as? NSSearchField === menuSearch {
            if let scene = store.scene { store.press(.filter(text: menuSearch.stringValue), on: scene) }
        } else { store.type(field.stringValue) }
    }

    override func sendEvent(_ event: NSEvent) {
        if event.type == .leftMouseDown || event.type == .rightMouseDown { menuReturn.cancel() }
        if event.type == .flagsChanged {
            store.numbering = !composing && event.modifierFlags.intersection([.command, .option, .control, .shift]) == .command
        }
        guard event.type == .keyDown, let scene = store.scene else { return super.sendEvent(event) }
        if composing || !event.isARepeat { menuReturn.cancel() }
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
        // A focused control owns Return. Only the active search editor may
        // accept the selected command or deliver a citation.
        if flags.isEmpty, [36, 76].contains(event.keyCode) {
            guard !search.isHidden, let editor = activeSearch.currentEditor(), editor === firstResponder else { return false }
        }
        if event.keyCode == 53 {
            guard !event.isARepeat else { return true }
            if store.referencesExpanded, scene.panel == nil, scene.peek == nil {
                store.referencesExpanded = false
                focusSearch()
                return true
            }
            touch = .button(id: "escape", on: nil)
        } else if case let .menu(_, _, groups, marked, _, _) = scene.panel {
            guard acceptsMenuChoice(scene) else {
                if flags.isEmpty, [36, 76].contains(event.keyCode), !event.isARepeat, !composing {
                    menuReturn.remember(scene, generation: store.openingGeneration, text: menuSearch.stringValue,
                                        clipboardGuard: store.clipboardGuard(button: true))
                }
                return [36, 76, 125, 126].contains(event.keyCode)
            }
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
            if flags == .command, let number = event.numberKey,
               let command = scene.buttons.first(where: { $0.id == "cite-row" && $0.off == nil }),
               let index = command.keys.firstIndex(where: { $0.modifiers == [.command] && $0.key == String(number) }) {
                guard !event.isARepeat, store.settled, scene.panel == nil, store.visibleRows.indices.contains(index) else { return true }
                touch = .button(id: command.id, on: .row(row: store.visibleRows[index]))
            } else if search, flags.isEmpty, event.keyCode == 123, scene.citation?.references.contains(where: { $0.added }) == true,
                      let editor = field.currentEditor(), editor.selectedRange == NSRange(location: 0, length: 0) {
                store.moveToken += 1
                return true
            } else if search, flags.isEmpty, [125, 126, 116, 121].contains(event.keyCode) {
                let steps: Int64 = [116, 121].contains(event.keyCode) ? 10 : 1
                touch = .move(steps: [125, 121].contains(event.keyCode) ? steps : -steps)
            } else if search, flags.isEmpty, event.keyCode == 51, field.stringValue.isEmpty {
                touch = .backspace
            } else if let button = scene.buttons.first(where: {
                $0.off == nil && $0.keys.contains { PickerActionKey($0)?.matches(key, modifiers: flags) == true }
            }) {
                guard !event.isARepeat || button.repeats else { return true }
                if button.id == "cite-row" { return true }
                if button.id == "row-menu" { showRowMenu(scene); return true }
                if button.id == "focus-footer" {
                    guard search else { return false }
                    store.focusFooter += 1
                    return true
                }
                touch = .button(id: button.id, on: nil)
            }
        }
        guard let touch else { return false }
        if !event.isARepeat || ![36, 76].contains(event.keyCode) {
            store.press(touch, on: scene)
            if case let .button(id, _) = touch, !flags.isEmpty || ![36, 76, 53].contains(event.keyCode) {
                store.press(.used(button: id, mouse: false), on: scene)
            }
        }
        return true
    }

    func showCitationVerification(_ model: CitationVerification) {
        if !pickerIsOpen { summon() }
        let sheet = NSWindow(contentViewController: NSHostingController(rootView:
            CitationVerificationView(model: model, size: CGSize(width: min(frame.width, 580), height: 460)) { [weak self] in
                if let self, let sheet = attachedSheet { endSheet(sheet) }
            }))
        beginSheet(sheet)
    }
}

/// Return belongs to the command the person saw. Only its drawing number
/// may advance while the engine catches up with the native field.
struct MenuReturn {
    private var pending: (opening: UInt64, generation: UInt64, title: String, text: String,
                          button: PickerButton, clipboardGuard: UInt64?)?

    mutating func cancel() { pending = nil }

    mutating func remember(_ scene: PickerScene, generation: UInt64, text: String, clipboardGuard: @autoclosure () -> UInt64?) {
        guard case let .menu(_, _, _, marked?, _, title) = scene.panel, marked == scene.main,
              let button = scene.buttons.first(where: { $0.id == marked && $0.off == nil }) else { return }
        pending = (scene.opening, generation, title, text, button, clipboardGuard())
    }

    mutating func drawn(_ scene: PickerScene, generation: UInt64, text: String, composing: Bool) -> PickerPress? {
        guard let saved = pending else { return nil }
        pending = nil
        guard !composing, saved.generation == generation, saved.opening == scene.opening,
              case let .menu(_, filter, _, marked, _, title) = scene.panel, title == saved.title,
              text.utf8.elementsEqual(saved.text.utf8) else { return nil }
        guard filter.utf8.elementsEqual(saved.text.utf8) else {
            pending = saved
            return nil
        }
        guard marked == saved.button.id, marked == scene.main, scene.buttons.contains(saved.button) else { return nil }
        return PickerPress(clipboardGuard: saved.clipboardGuard, opening: saved.opening, scene: scene.number,
                           what: .button(id: saved.button.id, on: nil))
    }
}

private struct SearchGlyph: View {
    @Environment(\.colorScheme) private var scheme
    var icon = SearchIcon.bird
    var scale = PickerScale()

    var body: some View {
        Group {
            switch icon {
            case .bird:
                if let image = PickerArt.image("pickerMark", in: scheme) {
                    Image(nsImage: image).resizable().scaledToFit()
                }
            case .magnifier:
                Image(systemName: "magnifyingglass").font(Font(scale.searchFont)).foregroundStyle(.secondary)
            case .none:
                Color.clear
            }
        }
        .frame(width: scale.iconWidth, height: scale.searchFont.pointSize * 1.4)
        .padding(.leading, scale.rowPadding)
        .accessibilityHidden(true)
    }
}
