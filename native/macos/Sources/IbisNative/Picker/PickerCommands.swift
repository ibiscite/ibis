import AppKit
import CIbisNative

typealias PickerCommand = PickerActionId

extension PickerStore {
    func action(_ id: PickerActionId) -> PickerAction? {
        screen?.actions.first { $0.id == id }
    }

    func key(for id: PickerActionId) -> PickerActionKey? {
        PickerActionKey(action(id)?.keys.first)
    }

    func matchingAction(_ character: String?, modifiers: NSEvent.ModifierFlags) -> PickerActionId? {
        screen?.actions.first { action in
            (action.group != nil || action.id == .actions || action.id == .copy)
                && action.keys.contains { PickerActionKey($0)?.matches(character, modifiers: modifiers) == true }
        }?.id
    }

    /// The reply decides availability. A native operation can still be in flight.
    func canRun(_ id: PickerActionId) -> Bool {
        guard !isOpening, !isDelivering, !isSearchingScreen, action(id)?.enabled == true else { return false }
        return switch id {
        case .focusFooter: searchField?.hasFocus == true
        case .format: !isChangingFormat
        case .whyFormat: settled && !isChangingFormat
        case .chooseLibrary, .locateLibrary: !choosingLibrary
        case .lookupOnline, .retractionCheck, .deadLinkCheck, .archiveLink, .saveArchiveLink,
             .addLookupBibtex, .addLookupZotero, .undoLookup, .copyOnlineResult: settled
        default: true
        }
    }

    func title(_ id: PickerActionId) -> String { action(id)?.label ?? "" }

    var noticeCommands: [PickerActionId] {
        guard let notice = engineNotice else { return [] }
        return [notice.command, notice.dismissible ? .dismissNotice : nil].compactMap { $0 }
    }

    /// The notice's buttons that can act now.
    var shownNoticeCommands: [PickerActionId] {
        noticeCommands.filter { canHoldFocus(.notice($0), focused: nil) }
    }

    func noticeHeight(_ grid: PickerGrid, width: CGFloat) -> CGFloat {
        guard let text = engineNotice?.text ?? clientProblem else { return 0 }
        let commands = engineNotice == nil ? [] : shownNoticeCommands
        // The close button is a symbol, except on the login offer, where it reads Not Now.
        let dismiss = commands.contains(.dismissNotice) && engineNotice?.prompt != .openAtLogin
        let recordingChoices = !screenRecordingFixes.isEmpty
        let titled = commands.filter { $0 != .dismissNotice || !dismiss }.map { title($0) }
        return PickerNoticeLine.height(text: text, actions: titled, dismiss: dismiss, grid: grid,
                                       width: width,
                                       lineLimit: recordingChoices ? nil : PickerNoticeLine.maximumLines)
            + (recordingChoices ? grid.status : 0)
    }

    @discardableResult
    func run(_ command: PickerCommand, repeating: Bool = false) -> Bool {
        guard canRun(command) else { return false }
        if repeating { return true }
        if NSApp.currentEvent?.type == .keyDown, [.page, .toggle, .actions].contains(command) {
            reportInput(command, mouse: false)
        }
        if let notice = engineNotice, notice.command == command {
            actOnNotice(notice)
            return true
        }
        switch command {
        case .focusFooter: moveKeyboardFocus(to: .actions)
        case .clearSearch: clearSearch()
        case .searchFromScreen: searchFromScreen()
        case .respondToNotice: return false
        case .dismissNotice: if let notice = engineNotice { dismissNotice(notice) }
        case .toggle: if let highlight { toggle(highlight) }
        case .page: edit()
        case .peek: togglePeek()
        case .format: openFormatMenu()
        case .whyFormat: openWhyFormat()
        case .keepOrder: keepOrder(!(state?.keepOrder ?? false))
        case .undo: undo()
        case .redo: redo()
        case .startOver: startOver()
        case .library: panel?.openLibrary?()
        case .openSource: panel?.openSource()
        case .openReference, .openAtPage, .revealInZotero: return false
        case .locateLibrary: panel?.chooseLibrary(locate: true)
        case .chooseLibrary: choosePickerLibrary()
        case .reload: reload()
        case .largerText: changeSize(1)
        case .smallerText: changeSize(-1)
        case .resetTextSize: resetSize()
        case .settings: panel?.openSettings?()
        case .actions: openActionsMenu()
        case .practice: startPractice()
        case .lookupOnline, .retractionCheck, .deadLinkCheck, .archiveLink, .saveArchiveLink,
             .addLookupBibtex, .addLookupZotero, .undoLookup:
            send(.online(command: command))
        case .copyOnlineResult:
            if let notice = engineNotice, notice.kind == .onlineResult {
                return withUtf8(notice.text) { ibis_native_copy_text($0) }
            }
        case .wordBibliography, .wordRefresh, .wordRestyle:
            // The command works on Word's document, so the picker gives Word back the keyboard.
            let format = state?.format
            panel?.dismiss()
            WordPane.shared.document(command, format: format)
        case .copy: deliver(copyOnly: true)
        case .deliver: deliver()
        case .allowPaste: PermissionHelper.shared.show()
        }
        return true
    }

    /// Run the highlighted command, or the row the person explicitly activated.
    func runPalette(row: ItemRef? = nil) -> Bool {
        guard inPalette else { return false }
        if let row {
            guard state?.query == query, rows.contains(where: { $0.id == row }) else { return true }
        }
        send(.runPalette(item: row))
        return true
    }

    func performPaletteEffect(_ effect: PickerPaletteEffect) {
        if let uri = effect.uri, let url = URL(string: uri) {
            if !NSWorkspace.shared.open(url) { reportFailedAction() }
        } else {
            run(effect.action)
        }
    }

    func runFix(_ fix: PickerFix?, item: ItemRef? = nil) {
        switch fix {
        case .chooseLibrary: panel?.chooseLibrary()
        case .locateLibrary: panel?.chooseLibrary(locate: true)
        case .reloadLibrary: reload()
        case .clearSearch: clearSearch()
        case .chooseFormat: openFormatMenu()
        case .editLocator, .editCitation: edit(item)
        case .openZotero: panel?.openSource()
        case .allowPaste: PermissionHelper.shared.show()
        case .allowScreenRecording: ScreenSnip.openSettings()
        case .useCopiedScreenshot: useCopiedScreenshot()
        case nil: break
        }
    }

    /// Return follows the engine's primary action for library and practice screens.
    func resolveLibraryIfNeeded() -> Bool {
        guard let empty = screen?.empty, empty.returnRunsPrimary, let primary = empty.primary else { return false }
        return run(primary.id)
    }

    /// The popover closed itself, by Escape or a click elsewhere.
    func editingClosed() {
        guard editing != nil else { return }
        closeEditing(refocus: false)
        returnFromPopover()
    }

    func returnFromPopover() {
        DispatchQueue.main.async { [weak self] in
            guard let self, let panel, panel.pickerIsOpen, editing == nil, explainingFormat == nil else { return }
            if panel.isKeyWindow || NSApp.keyWindow == nil { focusSearch() }
            else if !choosingLibrary { panel.dismiss() }
        }
    }

    // MARK: Native menus, opened at the control that owns them

    /// ⌘K: every command that can run now, grouped, with its key equivalent.
    func openActionsMenu() {
        guard !isOpening else { return }
        var selected: PickerCommand?
        panel?.popUp(actionsMenu { selected = $0 }, at: anchors[.actions])
        if selected != .reload || panel?.keyboardFocus?.wrappedValue == nil { restoreSearchFocus() }
        if let selected { run(selected) }
    }

    func actionsMenu(onSelect: @escaping (PickerCommand) -> Void) -> NSMenu {
        let menu = NSMenu()
        var group: String?
        for action in screen?.actions ?? [] where canRun(action.id) {
            guard let heading = action.group else { continue }
            if heading != group {
                if group != nil { menu.addItem(.separator()) }
                menu.addItem(.sectionHeader(title: heading))
                group = heading
            }
            let item = PickerMenuItem(action.label) { onSelect(action.id) }
            if let key = PickerActionKey(action.keys.first) {
                item.keyEquivalent = key.key
                item.keyEquivalentModifierMask = key.modifiers
            }
            if action.id == .keepOrder { item.state = state?.keepOrder == true ? .on : .off }
            menu.addItem(item)
        }
        return menu
    }

    /// The references of a citation with several: each one's page, order and removal.
    func openCitationMenu() {
        let menu = NSMenu()
        let entries = citation
        for (index, entry) in entries.enumerated() {
            let title = [entry.row.title, entry.note].compactMap { $0 }
                .joined(separator: " · ")
            let item = NSMenuItem(title: title, action: nil, keyEquivalent: "")
            let actions = NSMenu()
            let id = entry.row.id
            actions.addItem(PickerMenuItem(PickerWords.text(.editPage)) { [weak self] in self?.edit(id) })
            if entry.added {
                if index > 0 {
                    actions.addItem(PickerMenuItem(PickerWords.text(.moveEarlier)) { [weak self] in self?.reorder(id, by: -1) })
                }
                if index < entries.count - 1, entries[index + 1].added {
                    actions.addItem(PickerMenuItem(PickerWords.text(.moveLater)) { [weak self] in self?.reorder(id, by: 1) })
                }
                actions.addItem(.separator())
                actions.addItem(PickerMenuItem(PickerWords.text(.remove)) { [weak self] in self?.remove(id) })
            }
            item.submenu = actions
            item.image = NSImage(systemSymbolName: entry.added ? "checkmark.circle.fill" : entry.row.kind.symbol,
                                 accessibilityDescription: nil)
            menu.addItem(item)
        }
        if canRun(.keepOrder) {
            menu.addItem(.separator())
            let keep = PickerMenuItem(title(.keepOrder)) { [weak self] in self?.run(.keepOrder) }
            keep.state = state?.keepOrder == true ? .on : .off
            menu.addItem(keep)
        }
        if canRun(.undo) {
            let undo = PickerMenuItem(title(.undo)) { [weak self] in self?.undo() }
            if let binding = key(for: .undo) {
                undo.keyEquivalent = binding.key
                undo.keyEquivalentModifierMask = binding.modifiers
            }
            menu.addItem(undo)
        }
        panel?.popUp(menu, at: anchors[.citation])
        if panel?.pickerIsOpen == true { focusSearch() }
    }

    func openFormatMenu() {
        guard canRun(.format), let scope = formatScope, let screen, let formats = catalog?.formats,
              let choices = state?.formatChoices else { return }
        let preview = settled && !citation.isEmpty ? state?.revision : nil
        let formatMenu = PickerFormatMenu(revision: preview, store: self)
        let menu = formatMenu.menu
        if canRun(.whyFormat) {
            menu.addItem(PickerMenuItem(title(.whyFormat)) { [weak self] in self?.openWhyFormat() })
        }
        if let context = screen.formatContext { menu.addItem(.sectionHeader(title: context)) }
        let held = state?.formatHeld == true
        let remember = scope.project == nil && screen.formatOwner != nil
        if held {
            let usual = formats.first { $0.id == scope.format }?.name ?? PickerWords.text(.formatDefault)
            menu.addItem(PickerMenuItem(PickerWords.text(.formatLibraryUsual, usual)) { [weak self] in
                self?.useFormatOnce(nil)
            })
        }
        if let owner = screen.rememberedFormatOwner {
            let forget = PickerMenuItem(PickerWords.text(.formatForget, owner)) { [weak self] in self?.forgetFormat() }
            if let usual = formats.first(where: { $0.id == scope.usualFormat }) {
                forget.toolTip = PickerWords.text(.formatLibraryUsual, usual.name)
            }
            menu.addItem(forget)
        }
        if remember, let owner = screen.formatOwner {
            let once = PickerFormatMenu(revision: preview, store: self)
            addFormatChoices(choices, formats: formats, to: once, remembering: false, revision: preview)
            formatMenu.add(once, title: PickerWords.text(.formatForOne))
            menu.addItem(.separator())
            menu.addItem(.sectionHeader(title: PickerWords.text(.formatRememberFor, owner)))
        }
        addFormatChoices(choices, formats: formats, to: formatMenu, remembering: remember, revision: preview)
        withExtendedLifetime(formatMenu) { panel?.popUp(menu, at: anchors[.format]) }
        if panel?.pickerIsOpen == true, explainingFormat == nil { focusSearch() }
    }

    private func addFormatChoices(_ choices: PickerFormatChoices, formats: [PickerFormat], to menu: PickerFormatMenu,
                                  remembering: Bool, revision: UInt64?) {
        if let suggested = formats.first(where: { $0.id == choices.suggested }) {
            menu.menu.addItem(.sectionHeader(title: choices.suggestedLabel))
            addFormat(suggested, to: menu, remembering: remembering)
        }
        let pinned = choices.pinned.compactMap { id in formats.first { $0.id == id } }
        if !pinned.isEmpty {
            menu.menu.addItem(.sectionHeader(title: choices.pinnedLabel))
            for option in pinned { addFormat(option, to: menu, remembering: remembering) }
        }
        let recent = choices.recent.compactMap { id in formats.first { $0.id == id } }
        if !recent.isEmpty {
            menu.menu.addItem(.sectionHeader(title: choices.recentLabel))
            for option in recent { addFormat(option, to: menu, remembering: remembering) }
        }
        let more = PickerFormatMenu(revision: revision, store: self)
        var group: String?
        for option in formats {
            if option.group != group {
                group = option.group
                more.menu.addItem(.sectionHeader(title: option.group))
            }
            addFormat(option, to: more, remembering: remembering)
        }
        menu.add(more, title: choices.moreLabel)
    }

    private func addFormat(_ option: PickerFormat, to menu: PickerFormatMenu, remembering: Bool) {
        let remember = remembering && !option.onceOnly
        let item = PickerMenuItem(option.name) { [weak self] in
            if remember { self?.rememberFormat(option.id) } else { self?.useFormatOnce(option.id) }
        }
        let held = state?.formatHeld == true
        let current = remember ? !held : held || screen?.formatOwner == nil
        item.state = state?.format == option.id && current ? .on : .off
        menu.add(item, format: option.id)
    }
}

@MainActor
final class PickerMenuItem: NSMenuItem {
    let perform: () -> Void

    init(_ title: String, perform: @escaping () -> Void) {
        self.perform = perform
        super.init(title: title, action: #selector(activate), keyEquivalent: "")
        target = self
    }

    required init(coder: NSCoder) { fatalError() }
    @objc private func activate() { perform() }
}
