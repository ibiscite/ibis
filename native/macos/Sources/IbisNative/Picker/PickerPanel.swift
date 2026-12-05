import AppKit
import CIbisNative
import Combine
import SwiftUI

/// A nonactivating panel takes text without replacing the captured application.
/// It owns the window, its glass and the keyboard; SwiftUI draws the content.
/// Like Spotlight it is not resizable: its width follows the text size and its
/// height follows the content.
@MainActor
final class PickerPanel: NSPanel, NSWindowDelegate {
    let store: PickerStore
    private let host: NSHostingView<PickerView>
    private let peek: PeekPanel
    private let glass: SystemGlass
    private let chooser: (URL?) -> Void
    private let opener: (URL) -> Void
    private let visibleFrame: (NSScreen) -> NSRect
    private var placement: PickerPlacement
    private var shown = false
    private var opening: Task<Void, Never>?
    private var commandHold: Task<Void, Never>?
    private var observers: [NSObjectProtocol] = []
    private var preferences: Set<AnyCancellable> = []
    var keyboardFocus: FocusState<PickerControl?>.Binding?
    var openSettings: (() -> Void)?
    var openLibrary: (() -> Void)?
    /// Review shots open on one display for an invented app, never the one in front.
    var pinned: (app: String, name: String, screen: NSScreen?)?

    var pickerIsOpen: Bool { shown || opening != nil }
    var searchField: NSTextField? { store.searchField }
    var choosingLibrary: Bool {
        get { store.choosingLibrary }
        set { store.choosingLibrary = newValue }
    }

    init(store: PickerStore, chooseLibrary: @escaping (URL?) -> Void, useLibrary: @escaping (URL) -> Void,
         defaults: PreferenceStore,
         visibleFrame: @escaping (NSScreen) -> NSRect = { $0.visibleFrame }) {
        self.store = store
        chooser = chooseLibrary
        opener = useLibrary
        self.visibleFrame = visibleFrame
        placement = PickerPlacement(defaults: defaults)
        host = NSHostingView(rootView: PickerView(store: store))
        peek = PeekPanel()
        host.safeAreaRegions = []
        host.sizingOptions = []
        glass = SystemGlass(content: host, corner: 26)
        super.init(contentRect: NSRect(x: 0, y: 0, width: 640, height: 56),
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
        contentView = glass
        delegate = self
        observers.append(NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.accessibilityDisplayOptionsDidChangeNotification, object: nil, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.glass.refresh() }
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
            self?.appearance = switch choice {
            case .system: nil
            case .dark: NSAppearance(named: .darkAqua)
            case .light: NSAppearance(named: .aqua)
            }
        }.store(in: &preferences)
        store.objectWillChange.sink { [weak self] in
            DispatchQueue.main.async { self?.followStore() }
        }.store(in: &preferences)
    }

    /// Size the picker before placing Peek against it.
    private func followStore() {
        if let endedEditor, store.editorRequest == endedEditor, !store.isDelivering {
            self.endedEditor = nil
            dismiss()
            return
        }
        let grid = PickerGrid(s: store.scale)
        fitHeight()
        store.reconcileKeyboardFocus()
        guard shown, !store.isCapturingScreen else { return }
        peek.appearance = appearance
        peek.show(store.explainingFormat == nil ? store.peekRow : nil, rendered: store.renderedPeek, beside: frame,
                  grid: grid, visibleFrame: visibleFrame)
    }

    private var endedEditor: UInt64?

    func summonForEditor(_ request: UInt64) -> Bool {
        guard !store.isDelivering, !choosingLibrary, !store.isCapturingScreen else { return false }
        endedEditor = nil
        dismiss()
        place(on: NSScreen.main)
        store.presentForEditor(request)
        show()
        return true
    }

    func editorRequestEnded(_ request: UInt64) {
        guard shown, store.editorRequest == request else { return }
        if store.isDelivering { endedEditor = request } else { dismiss() }
    }

    deinit {
        observers.forEach(NSWorkspace.shared.notificationCenter.removeObserver)
    }

    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { false }

    func summon() {
        guard opening == nil else { return }
        if let pinned {
            place(on: pinned.screen ?? NSScreen.main, restore: false)
            store.present(app: pinned.app, name: pinned.name)
            show()
            return
        }
        let target = NSWorkspace.shared.frontmostApplication
        let app = target.flatMap { app in
            app.processIdentifier == ProcessInfo.processInfo.processIdentifier || app.bundleIdentifier == "com.apple.loginwindow"
                ? nil : app
        }
        guard let app, let id = app.bundleIdentifier else {
            present(app, focus: 0, identity: nil, choice: nil)
            return
        }
        let pid = app.processIdentifier
        let focus = ibis_native_opening_focus(pid)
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
            present(sameApp ? app : nil, focus: focus, identity: sameApp ? identity : nil, choice: sameApp ? choice : nil)
        }
    }

    private func present(_ app: NSRunningApplication?, focus: UInt32, identity: String?, choice: PasteChoice?) {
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
        store.present(app: appID, name: app?.localizedName, pid: app?.processIdentifier, identity: identity) {
            let site = withUtf8(appID) { id in
                withUtf8(identity) { identity in
                    ibis_native_capture(windowNumber, app?.processIdentifier ?? 0, focus, id, identity, policy)
                }
            }
            var bytes = [UInt8](repeating: 0, count: 1024)
            let length = ibis_native_take_selection(&bytes, bytes.count)
            let selection = length > 0 ? String(decoding: bytes.prefix(length), as: UTF8.self) : nil
            return (site.data.map { String(decoding: UnsafeBufferPointer(start: $0, count: site.len), as: UTF8.self) },
                    selection)
        }
        show()
    }

    private func show() {
        glass.refresh()
        host.layoutSubtreeIfNeeded()
        // Draw once before showing, so the glass never appears empty.
        host.displayIfNeeded()
        let reduceMotion = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        shown = true
        alphaValue = reduceMotion ? 1 : 0
        makeKeyAndOrderFront(nil)
        store.focusSearch()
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
        store.setOptionHeld(false)
        keyboardFocus?.wrappedValue = nil
    }

    func windowDidBecomeKey(_ notification: Notification) { store.panelKeyChanged(true) }

    func windowDidResignKey(_ notification: Notification) {
        store.panelKeyChanged(false)
        // A popover takes the keyboard; the picker stays open beneath it.
        if shown, !choosingLibrary, !store.isCapturingScreen, store.editing == nil, store.explainingFormat == nil { dismiss() }
    }

    /// Opens a native menu at the control that owns it. Footer menus open upward.
    func popUp(_ menu: NSMenu, at anchor: CGRect?) {
        let rect = anchor ?? CGRect(x: 16, y: host.bounds.height - 40, width: 0, height: 0)
        let top = host.isFlipped ? rect.minY : host.bounds.height - rect.minY
        menu.autoenablesItems = false
        menu.popUp(positioning: menu.items.last, at: NSPoint(x: rect.minX, y: top - 4), in: host)
    }

    private var proposedSize: CGSize {
        let grid = PickerGrid(s: store.scale)
        return CGSize(width: grid.width, height: store.height(grid))
    }

    private func placementDisplay(_ screen: NSScreen) -> PickerPlacement.Display {
        .init(screen, visible: visibleFrame(screen))
    }

    private func place(on screen: NSScreen?, restore: Bool = true) {
        guard let screen else { return }
        let next = placement.open(on: placementDisplay(screen), size: proposedSize,
                                  header: PickerGrid(s: store.scale).header, restore: restore)
        setFrame(next, display: true)
    }

    func fitHeight() {
        guard shown, let next = placement.fit(frame, size: proposedSize), frame.size != next.size else { return }
        setFrame(next, display: true)
    }

    func rememberPosition() {
        guard shown, let screen else { return }
        let next = placement.remember(frame, on: placementDisplay(screen), size: proposedSize)
        if frame != next { setFrame(next, display: true) }
        followStore()
    }

    func resetPosition() {
        let target = shown ? screen : PickerPlacement.targetScreen(for: NSWorkspace.shared.frontmostApplication)
        guard let target else { return }
        placement.reset(on: placementDisplay(target))
        if shown {
            place(on: target, restore: false)
            followStore()
        }
    }

    private func screensChanged() {
        guard shown else { return }
        let displays = NSScreen.screens.map(placementDisplay)
        if let next = placement.screensChanged(displays, size: proposedSize, header: PickerGrid(s: store.scale).header) {
            setFrame(next, display: true)
            followStore()
        }
    }

    func useLibrary(_ file: URL) { opener(file) }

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
        if store.resolveLibraryIfNeeded() { return }
        store.deliver(runAction: true)
    }

    override func sendEvent(_ event: NSEvent) {
        if event.type == .leftMouseDown, let field = store.searchField,
           field.bounds.contains(field.convert(event.locationInWindow, from: nil)) {
            store.reportInput(nil, mouse: true)
        }
        if event.type == .flagsChanged { flags(event.modifierFlags) }
        if event.type == .keyDown, routeKey(event) { return }
        super.sendEvent(event)
    }

    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        // Route Command keys before AppKit asks the focused field to handle them.
        if isKeyWindow, routeKey(event) { return true }
        return super.performKeyEquivalent(with: event)
    }

    private func flags(_ flags: NSEvent.ModifierFlags) {
        store.setOptionHeld(flags.intersection([.command, .option, .control, .shift]) == [.option])
        if flags.contains(.command) {
            guard commandHold == nil else { return }
            commandHold = Task { [weak store] in
                try? await Task.sleep(for: .seconds(1))
                if !Task.isCancelled { store?.showNumbers(true) }
            }
        } else {
            commandHold?.cancel()
            commandHold = nil
            store.showNumbers(false)
        }
    }

    /// One router for the picker's keys, so every command works from every control.
    func routeKey(_ event: NSEvent) -> Bool {
        let responder = (event.window ?? self).firstResponder
        guard (responder as? NSTextInputClient)?.hasMarkedText() != true else { return false }
        let modifiers = event.modifierFlags.intersection([.command, .option, .control, .shift])
        let key = event.specialKey
        let character = event.charactersIgnoringModifiers?.lowercased()
        let isReturn = key == .carriageReturn || key == .enter
        let searchFocused = store.searchField?.hasFocus == true
        if character == "\t" || character == "\u{19}", searchFocused, modifiers.isEmpty || modifiers == [.shift] {
            // Tab moves to the next control, as everywhere on the Mac; ⇧↩ adds. Shift-Tab moves to
            // the footer's last control, and stays in search when nothing can take the keyboard.
            if modifiers.isEmpty {
                // Practice and setup have their own controls; AppKit moves among them.
                return event.isARepeat || store.focusAfterSearch()
            } else if let command = store.matchingAction(character, modifiers: modifiers) {
                store.run(command, repeating: event.isARepeat)
            }
            return true
        }
        if isReturn {
            if modifiers == [.shift], searchFocused {
                // The engine adds what it highlights once earlier keys are answered, so a quick
                // ↓ ⇧↩ ↩ adds the row the person moved to.
                if !event.isARepeat { store.add() }
                return true
            }
            if modifiers.isEmpty, searchFocused {
                if !event.isARepeat { submit() }
                return true
            }
            if modifiers == [.option] {
                // Copy instead of pasting: the citation waits on the clipboard.
                if !event.isARepeat { store.deliver(copyOnly: true) }
                return true
            }
        }
        if modifiers.isEmpty, character == "\u{1b}" {
            if !event.isARepeat, !store.escape(returningToSearch: !searchFocused) { dismiss() }
            return true
        }
        if searchFocused, modifiers.isEmpty {
            if key == .upArrow || key == .downArrow {
                store.move(key == .upArrow ? -1 : 1)
                return true
            }
            if key == .delete, store.deleteInEmptyField() { return true }
        }
        if modifiers == [.command], let character, let number = Int(character), (1...9).contains(number) {
            if !event.isARepeat, store.selectNumber(number) { submit() }
            return true
        }
        guard let command = store.matchingAction(character, modifiers: modifiers) else { return false }
        return store.run(command, repeating: event.isARepeat)
    }
}
