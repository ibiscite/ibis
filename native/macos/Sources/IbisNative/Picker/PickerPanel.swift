import AppKit
import CIbisNative
import Combine
import Quartz
import SwiftUI

/// A nonactivating panel takes text without replacing the captured application.
/// It owns the window, its glass and the keyboard; SwiftUI draws the content.
/// The panel fits the visible content to the active display.
@MainActor
final class PickerPanel: NSPanel, NSWindowDelegate {
    let store: PickerStore
    private let host: NSHostingView<PickerView>
    private let peek: PeekPanel
    private let quickLook = QuickLookPDF()
    private let fileSharing = FileSharingPicker()
    private weak var quickLookPanel: QLPreviewPanel?
    private let surface: FloatingSurface
    private let chooser: (URL?) -> Void
    var dropped: ([URL]) -> Void = { _ in }
    private let visibleFrame: (NSScreen) -> NSRect
    private var placement: PickerPlacement
    private var shown = false
    private var awaitingStayRules = false
    private var focusReaderWhenReady = false
    private var verificationOnly = false
    private var opening: Task<Void, Never>?
    private var commandHold: Task<Void, Never>?
    private var observers: [NSObjectProtocol] = []
    private var preferences: Set<AnyCancellable> = []
    var keyboardFocus: FocusState<PickerControl?>.Binding?
    var openSettings: (() -> Void)?
    var openList: ((HomeLibraryListId) -> Void)?
    var addReference: (() -> Void)?
    var openHome: (([ItemRef]) -> Void)?
    var openHomeDraft: (([ItemRef]) -> Void)?
    var openPreview: ((PreviewOpenRequest) -> Void)?
    var checkDocument: ((URL) -> Void)?
    var checkClipboardCitations: (() -> Void)?
    private(set) var pickingReferences = false
    /// Review shots open on one display for an invented app, never the one in front.
    var pinned: (app: String, name: String, screen: NSScreen?)?

    var pickerIsOpen: Bool { shown || opening != nil }
    var searchField: NSTextField? { store.searchField }
    var peekHasPDF: Bool { peek.hasReader }

    func showQuickLook(_ uris: [String]) -> Bool {
        guard quickLook.setFiles(uris), let panel = QLPreviewPanel.shared() else { return false }
        quickLookPanel = panel
        if peek.isKeyWindow { focusSearch() }
        panel.updateController()
        panel.reloadData()
        panel.orderFront(self)
        panel.makeKey()
        return true
    }

    override func acceptsPreviewPanelControl(_ panel: QLPreviewPanel!) -> Bool { quickLook.hasFiles }

    override func beginPreviewPanelControl(_ panel: QLPreviewPanel!) { panel.dataSource = quickLook }

    override func endPreviewPanelControl(_ panel: QLPreviewPanel!) { panel.dataSource = nil }
    var choosingLibrary: Bool {
        get { store.choosingLibrary }
        set { store.choosingLibrary = newValue }
    }

    init(store: PickerStore, chooseLibrary: @escaping (URL?) -> Void,
         defaults: PreferenceStore,
         visibleFrame: @escaping (NSScreen) -> NSRect = { $0.visibleFrame }) {
        self.store = store
        chooser = chooseLibrary
        self.visibleFrame = visibleFrame
        placement = PickerPlacement(defaults: defaults)
        host = NSHostingView(rootView: PickerView(store: store))
        peek = PeekPanel()
        host.safeAreaRegions = []
        host.sizingOptions = []
        surface = FloatingSurface(content: host)
        super.init(contentRect: NSRect(origin: .zero, size: LayoutTokens.pickerFrame(store.effectiveSize)),
                   styleMask: [.borderless, .nonactivatingPanel],
                   backing: .buffered, defer: false)
        store.panel = self
        title = PickerWords.text(.panel)
        setAccessibilityLabel(title)
        isFloatingPanel = true
        level = .floating
        isOpaque = false
        backgroundColor = .clear
        hasShadow = true
        hidesOnDeactivate = false
        becomesKeyOnlyIfNeeded = false
        isMovableByWindowBackground = false
        acceptsMouseMovedEvents = true
        isExcludedFromWindowsMenu = true
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        contentView = surface
        delegate = self
        peek.returnToSearch = { [weak self] in self?.focusSearch() }
        peek.readerLostFocus = { [weak self] in self?.dismissIfUnfocused() }
        peek.previewChanged = { [weak self] in self?.placePeek() }
        peek.expandPreview = { [weak self] request in self?.openPreview?(request) }
        peek.runReaderShortcut = { [weak self] event in
            guard let self else { return false }
            let flags = event.modifierFlags.intersection([.command, .option, .control, .shift])
            switch store.matchingAction(event.shortcutCharacter?.lowercased(), modifiers: flags) {
            case .peek: focusSearch(); store.togglePeek(); return true
            case .quickLookPdf:
                peek.openReader()
                return true
            case let action? where [.actions, .keyboardHelp, .format, .citationDetails, .rowMenu].contains(action):
                focusSearch()
                return store.run(action, repeating: event.isARepeat)
            default: return false
            }
        }
        observers.append(NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.accessibilityDisplayOptionsDidChangeNotification, object: nil, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.surface.refresh() }
        })
        observers.append(NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.didActivateApplicationNotification, object: nil, queue: .main
        ) { [weak store] notification in
            let pid = (notification.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication)?
                .processIdentifier
            MainActor.assumeIsolated {
                if let pid { store?.pasteTargetActivated(pid) }
            }
        })
        NotificationCenter.default.publisher(for: NSApplication.didChangeScreenParametersNotification)
            .sink { [weak self] _ in self?.screensChanged() }
            .store(in: &preferences)
        store.$appearance.removeDuplicates().sink { [weak self] choice in
            self?.appearance = choice.native
        }.store(in: &preferences)
        store.objectWillChange.sink { [weak self] in
            DispatchQueue.main.async { self?.followStore() }
        }.store(in: &preferences)
        store.$pickerSize.removeDuplicates().dropFirst().sink { [weak self] _ in
            DispatchQueue.main.async { self?.fitFrame() }
        }.store(in: &preferences)
        store.$state.map { $0?.screen.size }.removeDuplicates().dropFirst().sink { [weak self] _ in
            DispatchQueue.main.async { self?.fitFrame() }
        }.store(in: &preferences)
    }

    /// Keys pressed while the picker opens, for what it will show: a command, an arrow or Add, and all that
    /// follows it. They run in their order once it is open, and those that need the library once it is read.
    private var heldKeys: [NSEvent] = []

    private func hold(_ event: NSEvent, _ character: String?, _ modifiers: NSEvent.ModifierFlags) -> Bool {
        guard store.isOpening || !heldKeys.isEmpty else { return false }
        if heldKeys.isEmpty {
            let arrow = modifiers.isEmpty && [.upArrow, .downArrow].contains(event.specialKey)
                && store.searchField?.hasFocus == true
            let adds = PickerActionKey(store.screen?.addKey)?.matches(character, modifiers: modifiers) == true
            // Before the first screen there is no list of commands. Editing and Quit stay the system's.
            let command = store.screen == nil
                ? modifiers.contains(.command) && !["a", "c", "v", "x", "z", "q"].contains(character) && Int(character ?? "") == nil
                : store.matchingAction(character, modifiers: modifiers).map { ![.undo, .redo, .copy].contains($0) } ?? false
            guard arrow || adds || command else { return false }
        } else if modifiers == [.command], character == "q" {
            return false
        }
        // A number would cite a row nobody has seen yet.
        if !(modifiers == [.command] && Int(character ?? "") != nil) { heldKeys.append(event) }
        return true
    }

    private func runHeldKeys() {
        let keys = heldKeys
        heldKeys = []
        for (index, key) in keys.enumerated() where shown {
            if needsLibrary(key) {
                heldKeys = Array(keys[index...])
                return
            }
            host.layoutSubtreeIfNeeded()
            if key.modifierFlags.contains(.command), isKeyWindow { NSApp.sendEvent(key) } else { sendEvent(key) }
        }
    }

    /// A picker opens before a slow library is read. Until then most commands are off and there is no row to move from or add.
    private func needsLibrary(_ event: NSEvent) -> Bool {
        guard store.libraryLoading, !store.formatMenuOpen else { return false }
        let modifiers = event.modifierFlags.intersection([.command, .option, .control, .shift])
        let character = event.shortcutCharacter?.lowercased()
        if modifiers.isEmpty, [.upArrow, .downArrow].contains(event.specialKey) { return store.highlight == nil }
        if PickerActionKey(store.screen?.addKey)?.matches(character, modifiers: modifiers) == true { return store.highlight == nil }
        return store.matchingAction(character, modifiers: modifiers).map { store.action($0)?.enabled != true } ?? false
    }

    private func followStore() {
        if !store.isOpening, !heldKeys.isEmpty { runHeldKeys() }
        if awaitingStayRules, !store.isOpening {
            awaitingStayRules = false
            if !isKeyWindow { dismissUnlessCompanion() }
        }
        if store.citationVerification != nil {
            peek.hide()
            return
        }
        if let endedEditor, store.editorRequest == endedEditor, !store.isDelivering {
            self.endedEditor = nil
            dismiss()
            return
        }
        store.reconcileKeyboardFocus()
        placePeek()
    }

    private func placePeek() {
        guard shown, store.citationVerification == nil, !store.isCapturingScreen else { return }
        peek.appearance = appearance
        peek.show(store.formatMenuOpen ? nil : store.peekRow, rendered: store.renderedPeek, beside: frame,
                  textSize: store.textSize, visibleFrame: visibleFrame, store: store)
        if store.peek == nil { focusReaderWhenReady = false }
        if focusReaderWhenReady, peek.hasReader, isKeyWindow {
            focusReaderWhenReady = false
            peek.makeKeyAndOrderFront(nil)
        } else if store.renderedPeek != nil, !peek.loadingPreview {
            focusReaderWhenReady = false
        }
    }

    func focusPeekWhenReady() {
        focusReaderWhenReady = store.peek != nil
        placePeek()
    }

    func summonPractice() {
        place(on: NSScreen.main)
        store.presentPractice()
        show()
    }

    private var endedEditor: String?

    func summonForEditor(_ request: String) -> Bool {
        guard !store.isDelivering, !choosingLibrary, !store.isCapturingScreen else { return false }
        endedEditor = nil
        dismiss()
        place(on: NSScreen.main)
        store.presentForEditor(request)
        show()
        return true
    }

    func editorRequestEnded(_ request: String) {
        guard shown, store.editorRequest == request else { return }
        if store.isDelivering { endedEditor = request } else { dismiss() }
    }

    deinit {
        observers.forEach(NSWorkspace.shared.notificationCenter.removeObserver)
    }

    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { false }

    func chooseReferencesForHome() {
        pickingReferences = true
        if pickerIsOpen { focusSearch() }
        else { summon() }
    }

    func summonFromSystem<Result>(_ prepare: () -> Result) -> Result {
        dismiss()
        place(on: NSScreen.main)
        store.present(app: nil)
        let result = prepare()
        show()
        return result
    }

    /// The menu can summon a closed picker. Wait for both the front app
    /// capture and the engine's action list before running the picker's key.
    func searchFromScreen() {
        if !pickerIsOpen { summon() }
        Task { [opening] in
            await opening?.value
            guard opening?.isCancelled != true, shown else { return }
            await store.runWhenOpened(.searchFromScreen)
        }
    }

    /// Say in the picker why dropped files were not used.
    func refuse(_ text: String) {
        if shown { store.refuse(text) } else { summonFromSystem { store.refuse(text) } }
    }

    func beginLookup(_ intent: PickerIntent) -> Bool {
        guard store.canBeginLookup else { return false }
        if !shown { return summonFromSystem { store.beginLookup(intent) } }
        let accepted = store.beginLookup(intent)
        if accepted, !isKeyWindow { focusSearch() }
        return accepted
    }

    func showCitationVerification(_ verification: CitationVerification) {
        if shown {
            store.closeCitationDetails()
            store.closeFormatMenu()
            store.keyboardHelpOpen = false
            store.citationVerification = verification
            makeFirstResponder(nil)
        } else {
            summonFromSystem {
                verificationOnly = true
                store.citationVerification = verification
            }
        }
    }

    func closeCitationVerification() {
        if verificationOnly { dismiss() }
        else {
            store.citationVerification = nil
            focusSearch()
        }
    }

    /// The opening shortcut. A picker standing behind another app opens anew for the window in front;
    /// one with the keyboard closes.
    func shortcutPressed(overAnotherApp: Bool = ibis_native_press_takes_target()) {
        if !pickerIsOpen {
            summon()
        } else if overAnotherApp, shown, !choosingLibrary {
            // A paper under review stays, and Return only copies.
            guard store.screen?.addition == nil else { return focusSearch() }
            dismiss()
            summon()
        } else if store.keepOpen, !isKeyWindow {
            focusSearch()
        } else {
            dismiss()
        }
    }

    func summon(takeFocus: Bool = true) {
        guard opening == nil else { return }
        if let pinned {
            place(on: pinned.screen ?? NSScreen.main, restore: false)
            store.present(app: pinned.app, name: pinned.name)
            show(takeFocus: takeFocus)
            return
        }
        let target = NSWorkspace.shared.frontmostApplication
        let app = target.flatMap { app in
            app.processIdentifier == ProcessInfo.processInfo.processIdentifier || app.bundleIdentifier == "com.apple.loginwindow"
                ? nil : app
        }
        guard let app, let id = app.bundleIdentifier else {
            present(app, focus: 0, identity: nil, choice: nil, takeFocus: takeFocus)
            return
        }
        let pid = app.processIdentifier
        let focus = ibis_native_opening_focus(pid)
        let wordDestination = AccessibilityWindow.WordDestination(app)
        var bytes = [UInt8](repeating: 0, count: 64)
        let length = ibis_native_capture_identity(pid, &bytes, bytes.count)
        let identity = length > 0 ? String(decoding: bytes.prefix(length), as: UTF8.self) : nil
        let request = PickerCapturePolicyRequest(app: id, identity: identity)
        opening = Task { [weak self] in
            guard let self else { return }
            let choice = await store.capturePolicy(request)
            guard !Task.isCancelled else { return }
            opening = nil
            let current = NSWorkspace.shared.frontmostApplication
            let sameApp = !app.isTerminated && current?.processIdentifier == pid
            present(sameApp ? app : nil, focus: focus, identity: sameApp ? identity : nil,
                    choice: sameApp ? choice : nil, wordDestination: sameApp ? wordDestination : nil,
                    takeFocus: takeFocus)
        }
    }

    private func present(_ app: NSRunningApplication?, focus: UInt32, identity: String?, choice: PasteChoice?,
                         wordDestination: AccessibilityWindow.WordDestination? = nil, takeFocus: Bool) {
        place(on: PickerPlacement.targetScreen(for: app))
        let appID = app?.bundleIdentifier
        let policy: IbisCaptureChoice = switch choice {
        case .none: IbisCaptureUnavailable
        case .some(let value) where !value.enabled: IbisCaptureOff
        case .some(let value): switch value.preference {
            case .copyOnly: IbisCaptureCopyOnly
            case .paste: IbisCapturePaste
            case .none: IbisCaptureDefault
        }
        }
        let file = app.flatMap(AccessibilityWindow.documentURL)
        let document = store.historyEnabled ? file.map(AccessibilityWindow.historyDocument) : nil
        store.present(app: appID, name: app?.localizedName, pid: app?.processIdentifier,
                      identity: identity, historyDocument: document, wordDestination: wordDestination) {
            let site = withUtf8(appID) { id in
                withUtf8(identity) { identity in
                    ibis_native_capture(windowNumber, app?.processIdentifier ?? 0, focus, id, identity, policy)
                }
            }
            var bytes = [UInt8](repeating: 0, count: 1024)
            let length = ibis_native_take_text(0, &bytes, bytes.count)
            let selection = length > 0 ? String(decoding: bytes.prefix(length), as: UTF8.self) : nil
            let linkLength = ibis_native_take_text(1, &bytes, bytes.count)
            let clue: PickerIntent?
            if NSApp.isActive, let reader = NSApp.keyWindow as? PreviewNativeWindow {
                clue = .suggest(source: .pdf, text: reader.title)
            } else if let file, file.pathExtension.lowercased() == "pdf" {
                clue = .suggest(source: .pdf, text: file.lastPathComponent)
            } else if linkLength > 0 {
                clue = .suggest(source: .browser, text: String(decoding: bytes.prefix(linkLength), as: UTF8.self))
            } else {
                clue = nil
            }
            return (site.data.map { String(decoding: UnsafeBufferPointer(start: $0, count: site.len), as: UTF8.self) },
                    selection, clue)
        }
        store.openDocument = file
        show(takeFocus: takeFocus)
    }

    func show(takeFocus: Bool = true) {
        surface.refresh()
        host.layoutSubtreeIfNeeded()
        // Draw once before showing, so the glass never appears empty.
        host.displayIfNeeded()
        let reduceMotion = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        shown = true
        fitFrame()
        alphaValue = reduceMotion ? 1 : 0
        if takeFocus {
            makeKeyAndOrderFront(nil)
            if store.citationVerification == nil { store.focusSearch() }
        } else {
            orderFrontRegardless()
        }
        if !reduceMotion {
            NSAnimationContext.runAnimationGroup { context in
                context.duration = 0.12
                animator().alphaValue = 1
            }
        }
    }

    func dismiss(forDelivery: Bool = false) {
        opening?.cancel()
        opening = nil
        guard shown else { return }
        shown = false
        heldKeys = []
        awaitingStayRules = false
        pickingReferences = false
        focusReaderWhenReady = false
        verificationOnly = false
        store.citationVerification = nil
        quickLookPanel?.orderOut(nil)
        commandHold?.cancel()
        commandHold = nil
        store.dismiss(forDelivery: forDelivery)
        peek.hide()
        if forDelivery || NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            orderOut(nil)
        } else {
            NSAnimationContext.runAnimationGroup { context in
                context.duration = 0.08
                animator().alphaValue = 0
            } completionHandler: { [weak self] in
                MainActor.assumeIsolated {
                    guard let self, !self.shown else { return }
                    self.orderOut(nil)
                }
            }
        }
    }

    func focusSearch() {
        makeKeyAndOrderFront(nil)
        store.focusSearch()
    }

    func prepareForScreenCapture() {
        commandHold?.cancel()
        commandHold = nil
        store.showNumbers(false)
        keyboardFocus?.wrappedValue = nil
    }

    func windowDidBecomeKey(_ notification: Notification) {
        awaitingStayRules = false
        store.panelKeyChanged(true)
    }

    func windowDidResignKey(_ notification: Notification) {
        store.panelKeyChanged(false)
        commandHold?.cancel()
        commandHold = nil
        store.showNumbers(false)
        dismissIfUnfocused()
    }

    private func dismissIfUnfocused() {
        // AppKit settles the new key window after the resignation notification.
        DispatchQueue.main.async { [weak self] in
            guard let self, !isKeyWindow else { return }
            dismissUnlessCompanion()
        }
    }

    private func dismissUnlessCompanion() {
        guard shown, !store.isDelivering, !peek.isKeyWindow,
              !(NSApp.keyWindow is PreviewNativeWindow), quickLookPanel?.isVisible != true,
              attachedSheet == nil, store.editing == nil, store.explainingFormat == nil,
              !store.formatMenuOpen, !store.citationDetailsOpen else { return }
        if store.screen == nil, store.isOpening {
            awaitingStayRules = true
            return
        }
        if store.keepOpen, store.highlightCard != nil { store.send(.dismissSuggestion) }
        for rule in store.screen?.stayRules ?? [] {
            let stay = switch rule {
            case .keepOpen: store.keepOpen
            case .reviewingAddition: store.screen?.addition != nil
            case .readingScreen: store.isSearchingScreen || store.isCapturingScreen
            case .chooserOpen: choosingLibrary
            case .ownWindowActive: NSApp.isActive && NSApp.keyWindow != nil
            }
            if stay { return }
        }
        dismiss()
    }

    /// Opens a native menu at the control that owns it. Footer menus open upward.
    func popUp(_ menu: NSMenu, at anchor: CGRect?) {
        let rect = anchor ?? CGRect(x: 16, y: host.bounds.height - 40, width: 0, height: 0)
        let top = host.isFlipped ? rect.minY : host.bounds.height - rect.minY
        menu.autoenablesItems = false
        menu.popUp(positioning: menu.items.last, at: NSPoint(x: rect.minX, y: top - 4), in: host)
    }

    func shareFile(_ file: URL, for item: ItemRef) {
        guard shown else { return }
        var rect = store.anchors[.referenceRow(item)] ?? host.bounds
        if !host.isFlipped { rect.origin.y = host.bounds.height - rect.maxY }
        fileSharing.show([file], relativeTo: rect, of: host)
    }

    private func placementDisplay(_ screen: NSScreen) -> PickerPlacement.Display {
        .init(screen, visible: visibleFrame(screen))
    }

    private func openingSize(on display: PickerPlacement.Display) -> CGSize {
        let available = PickerPlacement.openingLimit(in: display.visible, inset: CGFloat(LayoutTokens.pickerInset))
        let preferred = LayoutTokens.pickerFrame(store.effectiveSize)
        return CGSize(width: min(preferred.width, available.width), height: min(preferred.height, available.height))
    }

    private func place(on screen: NSScreen?, size: CGSize? = nil, restore: Bool = true) {
        guard let screen else { return }
        let display = placementDisplay(screen)
        let opening = size ?? openingSize(on: display)
        let next = placement.open(on: display, size: opening, header: MacLayout.initialHeight,
                                  restore: restore, inset: CGFloat(LayoutTokens.pickerInset),
                                  placement: store.pickerPlacement)
        store.limitHeight(to: next.height)
        setFrame(next, display: true)
    }

    /// Refit only for an explicit size change or a change of display.
    func fitFrame() {
        guard shown, let display = placement.display else { return }
        let size = openingSize(on: display)
        let inset = CGFloat(LayoutTokens.pickerInset)
        guard let next = placement.fit(frame, size: size, inset: inset) else { return }
        store.limitHeight(to: next.height)
        if frame != next { setFrame(next, display: true) }
    }

    func rememberPosition() {
        guard shown, let screen else { return }
        let display = placementDisplay(screen)
        let next = placement.remember(frame, on: display, size: frame.size, inset: CGFloat(LayoutTokens.pickerInset))
        if frame != next { setFrame(next, display: true) }
        fitFrame()
    }

    func windowDidResize(_ notification: Notification) { placePeek() }

    func resetPosition() {
        let target = shown ? screen : PickerPlacement.targetScreen(for: NSWorkspace.shared.frontmostApplication)
        guard let target else { return }
        placement.reset(on: placementDisplay(target))
        if shown {
            place(on: target, size: frame.size, restore: false)
            fitFrame()
        }
    }

    private func screensChanged() {
        guard shown else { return }
        let displays = NSScreen.screens.map(placementDisplay)
        if let next = placement.screensChanged(displays, size: frame.size, header: MacLayout.initialHeight,
                                               inset: CGFloat(LayoutTokens.pickerInset)) {
            setFrame(next, display: true)
            fitFrame()
        }
    }

    func chooseLibrary(locate: Bool = false) {
        let missing = locate ? store.catalog?.libraries.first?.file.map { URL(fileURLWithPath: $0) } : nil
        chooser(missing)
    }

    func openSource() {
        if let file = store.catalog?.libraries.first?.file {
            NSWorkspace.shared.open(URL(fileURLWithPath: file))
        } else if let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: "org.zotero.zotero") {
            NSWorkspace.shared.openApplication(at: url, configuration: NSWorkspace.OpenConfiguration())
        }
    }

    /// Return delivers what the footer shows; with no library yet, it finds one.
    func submit() {
        store.deliver(runAction: true)
    }

    override func sendEvent(_ event: NSEvent) {
        if event.type == .leftMouseDown, let field = store.searchField,
           field.bounds.contains(field.convert(event.locationInWindow, from: nil)) {
            store.reportInput(nil, mouse: true)
            store.searchSelectionIsSeeded = false
        }
        if event.type == .flagsChanged { flags(event.modifierFlags) }
        if event.type == .keyDown {
            if store.isOpening, keyboardFocus?.wrappedValue == nil, !store.formatMenuOpen,
               store.searchField?.hasFocus != true {
                host.layoutSubtreeIfNeeded()
                store.focusSearch()
            }
            if routeKey(event) { return }
            store.searchSelectionIsSeeded = false
            let modifiers = event.modifierFlags.intersection([.command, .option, .control])
            if keyboardFocus?.wrappedValue != nil, store.searchVisible, !store.formatMenuOpen, !store.citationDetailsOpen,
               modifiers.isEmpty, event.specialKey == nil, let text = event.characters, text != " ",
               text.unicodeScalars.contains(where: { !CharacterSet.controlCharacters.contains($0) }) {
                keyboardFocus?.wrappedValue = nil
                store.focusSearch()
            }
        }
        super.sendEvent(event)
    }

    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        // Route Command keys before AppKit asks the focused field to handle them.
        if isKeyWindow {
            if routeKey(event) { return true }
            // Select All makes the selection the person's own.
            store.searchSelectionIsSeeded = false
        }
        return super.performKeyEquivalent(with: event)
    }

    private func flags(_ flags: NSEvent.ModifierFlags) {
        if flags.contains(.command) {
            guard commandHold == nil else { return }
            commandHold = Task { [weak store] in
                try? await Task.sleep(for: .milliseconds(500))
                if !Task.isCancelled { store?.showNumbers(true) }
            }
        } else {
            commandHold?.cancel()
            commandHold = nil
            store.showNumbers(false)
        }
    }

    /// Whether the system's Copy has something the person selected here. A search that Ibis
    /// selected, so typing replaces it, is not that.
    private var hasOwnSelection: Bool {
        if store.searchSelectionIsSeeded, store.searchField?.hasFocus == true { return false }
        let copy = NSMenuItem(title: "", action: #selector(NSText.copy(_:)), keyEquivalent: "")
        var next = firstResponder
        while let responder = next {
            if responder.responds(to: #selector(NSText.copy(_:))) {
                return (responder as? NSUserInterfaceValidations)?.validateUserInterfaceItem(copy) == true
            }
            next = responder.nextResponder
        }
        return false
    }

    private func tabInDetails(backwards: Bool) -> Bool {
        guard store.editingTarget != nil, let order = store.catalog?.detailsTabOrder else { return false }
        let controls = order.compactMap { control -> NSControl? in
            switch control {
            case .locatorKind: store.locatorMenu
            case .locatorValue: store.locatorField
            case .prefix: store.prefixField
            case .suffix: store.suffixField
            case .showAs: store.formMenu
            }
        }.filter { $0.window != nil && !$0.isHiddenOrHasHiddenAncestor }
        guard let current = controls.firstIndex(where: {
            $0.window?.firstResponder === $0 || ($0 as? NSTextField)?.hasFocus == true
        }) else { return false }
        let next = current + (backwards ? -1 : 1)
        if controls.indices.contains(next) {
            let control = controls[next]
            control.window?.makeFirstResponder(control)
        } else {
            store.closeCitationDetails()
        }
        return true
    }

    /// One router for the picker's keys, so every command works from every control.
    func routeKey(_ event: NSEvent) -> Bool {
        let responder = (event.window ?? self).firstResponder
        guard (responder as? NSTextInputClient)?.hasMarkedText() != true else { return false }
        if store.citationVerification != nil {
            if event.charactersIgnoringModifiers == "\u{1b}" {
                if !event.isARepeat { closeCitationVerification() }
                return true
            }
            return false
        }
        let modifiers = event.modifierFlags.intersection([.command, .option, .control, .shift])
        let key = event.specialKey
        let isReturn = key == .carriageReturn || key == .enter
        let character = isReturn ? "\r" : event.shortcutCharacter?.lowercased()
        let searchFocused = store.searchField?.hasFocus == true
        if modifiers.isEmpty, character == "\u{1b}" {
            heldKeys = []
            if !event.isARepeat, !store.escape(returningToSearch: !searchFocused) { dismiss() }
            return true
        }
        if hold(event, character, modifiers) { return true }
        if store.formatMenuOpen {
            switch store.matchingAction(character, modifiers: modifiers) {
            case .format:
                if !event.isARepeat { store.closeFormatMenu() }
                return true
            case .actions:
                if !event.isARepeat { store.closeFormatMenu(refocus: false); store.run(.actions) }
                return true
            case .keyboardHelp:
                return store.run(.keyboardHelp, repeating: event.isARepeat)
            default:
                return false
            }
        }
        if event.keyCode == 48, modifiers.isEmpty || modifiers == [.shift],
           tabInDetails(backwards: modifiers.contains(.shift)) { return true }
        // The citation, unless the person marked other text to copy.
        if store.matchingAction(character, modifiers: modifiers) == .copy, hasOwnSelection { return false }
        if PickerActionKey(store.screen?.addKey)?.matches(character, modifiers: modifiers) == true {
            // Add waits behind a queued search, so the engine decides against the new matches.
            if !event.isARepeat { store.addAndSearch() }
            return true
        }
        if store.citationDetailsOpen {
            let editing = store.editing != nil
            if isReturn, modifiers.isEmpty, editing, responder is NSTextView {
                if !event.isARepeat { submit() }
                return true
            }
            // The references take arrows, Delete and typing; commands still run.
            guard modifiers.contains(.command) || isReturn,
                  let command = store.matchingAction(character, modifiers: modifiers) else {
                return false
            }
            if isReturn, editing, command == .page {
                if !event.isARepeat { store.closeEditing() }
                return true
            }
            return store.run(command, repeating: event.isARepeat)
        }
        if character == "\t" || character == "\u{19}", searchFocused, modifiers.isEmpty || modifiers == [.shift] {
            if store.isReloading { return true }
            // Tab moves to the next control. Shift-Tab moves to the footer's last control,
            // and stays in search when nothing can take the keyboard.
            if modifiers.isEmpty {
                // Practice and setup have their own controls; AppKit moves among them.
                return event.isARepeat || store.focusAfterSearch()
            } else if let command = store.matchingAction(character, modifiers: modifiers) {
                store.run(command, repeating: event.isARepeat)
            }
            return true
        }
        if isReturn {
            if modifiers.isEmpty, !searchFocused, keyboardFocus?.wrappedValue != nil {
                return false
            }
            let submits = switch store.screen?.enterAction {
            case .runPalette, .recovery, .confirmAddition: true
            case .deliver: searchFocused || !store.searchVisible
            case nil: searchFocused
            }
            if modifiers.isEmpty, submits {
                if !event.isARepeat { submit() }
                return true
            }
        }
        if searchFocused, modifiers.isEmpty {
            if key == .upArrow || key == .downArrow {
                store.move(key == .upArrow ? -1 : 1)
                return true
            }
            if key == .delete, !store.inPalette, store.query.isEmpty, !store.added.isEmpty {
                return event.isARepeat || store.deleteInEmptyField()
            }
        }
        if let command = store.matchingAction(character, modifiers: modifiers) {
            let handled = store.run(command, repeating: event.isARepeat)
            return handled || command == .undo || command == .redo || command == .copy
        }
        if searchFocused, !store.inPalette, character == "v", modifiers == [.command],
           let editor = store.searchField?.currentEditor(),
           let text = NSPasteboard.general.string(forType: .string),
           store.pasteMultiline(text, replacing: editor.selectedRange) {
            return true
        }
        if !store.inPalette, modifiers == [.command], let character, let number = Int(character), (1...9).contains(number) {
            if !event.isARepeat { _ = store.selectNumber(number, deliverNow: true) }
            return true
        }
        return false
    }
}
