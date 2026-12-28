import AppKit

typealias PickerCommand = PickerActionId

extension PickerStore {
    func action(_ id: PickerActionId) -> PickerAction? {
        screen?.actions.first { $0.id == id }
    }

    func key(for id: PickerActionId) -> PickerActionKey? {
        PickerActionKey(action(id)?.keys.first)
    }

    var citationDetailsKey: PickerActionKey? {
        key(for: .citationDetails)
    }

    func matchingAction(_ character: String?, modifiers: NSEvent.ModifierFlags) -> PickerActionId? {
        screen?.actions.first { action in
            (action.group != nil || action.id == .actions || action.id == .copy)
                && action.keys.contains { PickerActionKey($0)?.matches(character, modifiers: modifiers) == true }
        }?.id
    }

    /// The reply decides availability. A native operation can still be in flight.
    func canRun(_ id: PickerActionId) -> Bool {
        guard !isOpening, !isSearchingScreen, action(id)?.enabled == true else { return false }
        if isDelivering, id != .format || writingCitation { return false }
        if case .online? = action(id)?.intent { return settled }
        return switch id {
        case .focusFooter: searchField?.hasFocus == true
        case .format: !isChangingFormat
        case .whyFormat: settled && !isChangingFormat
        case .referenceList: settled && !isChangingFormat && !choosingForHome
        case .addReference: settled && !inPalette
        case .chooseLibrary, .locateLibrary, .chooseManuscript: !choosingLibrary
        case .copyOnlineResult, .saveCitationKeys: settled
        default: true
        }
    }

    func title(_ id: PickerActionId) -> String { action(id)?.label ?? "" }

    /// The citation's own commands, as the engine lists them.
    var citationCommands: [PickerAction] { screen?.actions.filter { $0.citationMenu && $0.enabled } ?? [] }

    var noticeCommands: [PickerActionId] {
        guard let notice = engineNotice else { return [] }
        return [notice.command, notice.dismissible ? .dismissNotice : nil].compactMap { $0 }
    }

    /// The notice's buttons that can act now.
    var shownNoticeCommands: [PickerActionId] {
        noticeCommands.filter { canHoldFocus(.notice($0), focused: nil) }
    }

    @discardableResult
    func run(_ command: PickerCommand, repeating: Bool = false) -> Bool {
        guard canRun(command) else { return false }
        if repeating && action(command)?.mayRepeat != true { return true }
        if [.page, .toggle, .actions].contains(command), NSApp?.currentEvent?.type == .keyDown {
            reportInput(command, mouse: false)
        }
        if command != .reviewAiAdditions, command != .checkLibrary,
           let notice = engineNotice, notice.kind != .tip, notice.command == command {
            actOnNotice(notice)
            return true
        }
        switch command {
        case .focusFooter: moveKeyboardFocus(to: canHoldFocus(.delivery, focused: nil) ? .delivery : .actions)
        case .clearSearch: clearSearch()
        case .suggestClipboard: suggestClipboard()
        case .searchFromScreen: searchFromScreen()
        case .readPagePhoto: readPagePhoto()
        case .respondToNotice: return false
        case .dismissNotice: if let notice = engineNotice { dismissNotice(notice) }
        case .openReference: send(.openReference(item: focusedEdit?.item))
        case .page: edit(focusedEdit ?? action(command)?.editTarget)
        case .citationDetails: openCitationDetails()
        case .peek:
            togglePeek()
        case .format: openFormatMenu()
        case .whyFormat: openWhyFormat()
        case .startOver: startOver()
        case .rowMenu: openRowMenu()
        case .library: choosePickerLibrary()
        case .addReference:
            if query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { panel?.addReference?() }
            else { return beginLookup(.addReference(sends: screen?.lookupSends, text: query)) }
        case .citedSinceOpening: panel?.openList?(.citedSinceOpening)
        case .reviewAiAdditions: panel?.openList?(.addedByAi)
        case .checkLibrary: panel?.checkLibrary?()
        case .resetPosition: panel?.resetPosition()
        case .openIbisWindow: panel?.openHome?([])
        case .verifyCitations, .checkCopiedCitation:
            reportInput(command, mouse: NSApp?.currentEvent?.type != .keyDown)
            panel?.checkClipboardCitations?(command)
        case .shareReferences:
            guard settled else { return false }
            panel?.openHomeDraft?(citation.map(\.row.id))
        case .openSource: panel?.openSource()
        case .locateLibrary: panel?.chooseLibrary(locate: true)
        case .chooseLibrary: choosePickerLibrary()
        case .chooseManuscript: chooseManuscript()
        case .reload: reload()
        case .largerText: changeSize(1)
        case .smallerText: changeSize(-1)
        case .resetTextSize: resetSize()
        case .settings: panel?.openSettings?()
        case .actions:
            if inPalette { send(.closePalette) }
            else { openCommands() }
            focusSearch()
        case .keyboardHelp: keyboardHelpOpen.toggle()
        case .practice: startPractice()
        case .copyOnlineResult:
            if let notice = engineNotice, notice.kind == .onlineResult {
                return copyText(notice.copies?.copyText ?? notice.text)
            }
        case .wordBibliography, .wordRefresh, .wordRestyle:
            // The command works on Word's document, so the picker gives Word back the keyboard.
            let format = state?.format
            let destination = wordDestination
            panel?.dismiss()
            WordPane.shared.document(command, format: format, destination: destination) { NoticeHUD.shared.show($0) }
        case .allowPaste: PermissionHelper.shared.show()
        case .allowFileAccess: Self.openPrivacy("Privacy_FilesAndFolders")
        default:
            if let variant = action(command)?.deliver { deliver(variant); return true }
            guard let intent = action(command)?.intent else { return false }
            send(intent)
            if command == .reopenLast { focusSearch() }
        }
        return true
    }

    /// Opens one list in System Settings › Privacy & Security.
    static func openPrivacy(_ anchor: String) {
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?\(anchor)") {
            NSWorkspace.shared.open(url)
        }
    }

    /// Run the highlighted command, or the row the person explicitly activated.
    func runPalette(row: ItemRef? = nil) -> Bool {
        guard inPalette || row != nil else { return false }
        if let row {
            guard state?.query == query, rows.contains(where: { $0.id == row }) else { return true }
        }
        deliver(clicked: row, runAction: true)
        return true
    }

    /// The one executor for what an engine reply asks: run a command as its key would,
    /// copy, open a link or file at its page, Quick Look, reveal, or save a copy.
    func performEffect(_ effect: PickerEffect, copy: ((PickerDragResult) -> Bool)? = nil) {
        // A command reports its own outcome, as when its key runs it.
        if case .run(let action) = effect {
            run(action)
            return
        }
        if case let .preview(reference, printed, words) = effect {
            panel?.openPreview?(PreviewOpenRequest(target: .item(reference), printed: printed, words: words))
            return
        }
        if case .highlights(let value) = effect {
            if panel?.pickerIsOpen == true, state?.query == query { savedHighlights = value }
            return
        }
        if case .reading(let value) = effect {
            // A turned part belongs to the view that asked for it. That view may have closed.
            if panel?.pickerIsOpen == true, state?.query == query, !value.turned || reading != nil { reading = value }
            return
        }
        let succeeded = switch effect {
        case .run, .preview, .highlights, .reading, .reopenLibrary: true
        case .copy(let text): copy?(PickerDragResult(html: nil, rtf: nil, text: text)) == true
        case .copyCitation(let content): copy?(content) == true
        case let .open(page, uri): openPickerLink(uri, at: page)
        case .quickLook(let uris): panel?.showQuickLook(uris) ?? false
        case .reveal(let uri):
            URL(string: uri).map { file in
                guard file.isFileURL else { return false }
                NSWorkspace.shared.activateFileViewerSelecting([file])
                return true
            } ?? false
        case let .attachments(files, item, open, read, save):
            showAttachments(files, for: item, read: read, open: open, save: save)
        case .saveCopy(let item, let name): saveCopy(of: item, suggesting: name)
        }
        if !succeeded { reportFailedAction() }
        else if copy != nil, let copyConfirmation { NoticeHUD.announce(copyConfirmation) }
    }

    private func openPickerLink(_ uri: String, at page: UInt64?) -> Bool {
        guard let url = URL(string: uri) else { return false }
        if url.isFileURL, let page, var target = URLComponents(url: url, resolvingAgainstBaseURL: false) {
            target.fragment = "page=\(page)"
            return target.url.map(openExternal) ?? false
        }
        return openExternal(url)
    }

    private func showAttachments(_ files: [PickerAttachment], for item: ItemRef, read: String, open: String, save: String) -> Bool {
        guard let panel, let revision = state?.revision else { return false }
        let menu = NSMenu()
        for file in files {
            let actions = NSMenu(title: file.label)
            menu.addItem(withTitle: file.label, action: nil, keyEquivalent: "").submenu = actions
            if file.canRead {
                actions.addItem(PickerMenuItem(read) { [weak self] in
                    guard let self, state?.revision == revision else { return }
                    send(.readAttachment(attachment: file.id, item: item, part: nil))
                })
            }
            if file.canOpen {
                actions.addItem(PickerMenuItem(open) { [weak self] in
                    guard let self, state?.revision == revision else { return }
                    send(.openAttachment(attachment: file.id, item: item))
                })
            }
            actions.addItem(PickerMenuItem(save) { [weak self] in
                guard let self, state?.revision == revision else { return }
                _ = saveCopy(of: item, suggesting: file.name, attachment: file.id)
            })
        }
        panel.popUp(menu, at: highlight == item ? anchors[.selectedRow] : anchors[.citation])
        restoreSearchFocus()
        return true
    }

    /// The save panel asks before replacing a file; the engine then copies.
    private func saveCopy(of item: ItemRef, suggesting name: String, attachment: String? = nil) -> Bool {
        guard let panel else { return false }
        let save = NSSavePanel()
        save.nameFieldStringValue = name
        save.canCreateDirectories = true
        save.beginSheetModal(for: panel) { [weak self] response in
            if response == .OK, let path = save.url?.path {
                let replace = FileManager.default.fileExists(atPath: path)
                if let attachment {
                    self?.send(.saveAttachment(attachment: attachment, destination: path, item: item, replace: replace))
                } else {
                    self?.send(.savePdfCopy(destination: path, item: item, replace: replace))
                }
            }
        }
        return true
    }

    typealias ReferenceAction = (label: String, binding: PickerActionKey?, perform: () -> Void)
    typealias ReferenceGroup = (label: String?, actions: [ReferenceAction])

    func referenceMenu(for item: ItemRef) -> [ReferenceGroup] {
        guard let menu = screen?.rowMenus.first(where: { $0.items.contains(item) }),
              let revision = state?.revision else { return [] }
        let current = { [weak self] in
            guard let self, self.settled, !self.inPalette, self.state?.revision == revision else { return false }
            return self.screen?.rowMenus.contains { $0.items.contains(item) } == true
        }
        // A context click can be on another row. Only advertise a shortcut
        // when it would act on the same reference as the menu item.
        let selected = screen?.rowMenuTarget == item
        let actions: [ReferenceAction] = menu.actions.map { entry in
            let id = entry.id
            let command = action(id)
            return (entry.label, selected ? key(for: id) : nil, { [weak self] in
                guard let self, current() else { return }
                switch id {
                case .toggle:
                    if self.screen?.rowMenuTarget == item, let intent = command?.intent { self.send(intent) }
                    else { self.toggle(item) }
                case .page: self.edit(command?.editTarget)
                case .peek: self.togglePeek(item)
                default: self.run(id)
                }
            })
        }
        var groups: [ReferenceGroup] = [(nil, actions)]
        for group in menu.groups {
            var commands: [ReferenceAction] = group.commands.map { command in
                let intent = PickerIntent.rowAction(action: command.id, item: item)
                let binding = screen?.actions.first { $0.enabled && $0.intent == intent }?.keys.first
                return (command.label, PickerActionKey(binding), { [weak self] in
                    guard current() else { return }
                    self?.send(intent)
                })
            }
            if group.commands.contains(where: { $0.id == .revealPdf }), offersReferenceFile(item) {
                commands.append((PickerWords.text(.copyFile), nil, { [weak self] in
                    if current() { self?.shareReferenceFile(item, copy: true) }
                }))
                commands.append((PickerWords.text(.windowShare), nil, { [weak self] in
                    if current() { self?.shareReferenceFile(item, copy: false) }
                }))
            }
            groups.append((group.label, commands))
        }
        return groups
    }

    private func shareReferenceFile(_ item: ItemRef, copy: Bool) {
        let press = copy ? (beginCopyPress(), NSPasteboard.general.changeCount) : nil
        Task {
            do {
                let file = try await referenceFile(item)
                if let (stillCurrent, changeCount) = press {
                    guard stillCurrent(), NSPasteboard.general.changeCount == changeCount else { return }
                    if FileSharingPicker.copy(file) {
                        if let copyConfirmation { NoticeHUD.shared.show(copyConfirmation, kind: .copy, animate: smallSurprises) }
                        return
                    }
                } else if let panel {
                    panel.shareFile(file, for: item)
                    return
                }
                reportFailedAction()
            } catch where !Task.isCancelled { reportFailedAction() }
            catch {}
        }
    }

    private func openRowMenu() {
        guard !practicing, let item = screen?.rowMenuTarget else { return }
        if inPalette {
            closePaletteForRowMenu(item)
            return
        }
        let menu = nativeReferenceMenu(for: item)
        guard !menu.items.isEmpty else { return }
        panel?.popUp(menu, at: highlight == item ? anchors[.selectedRow] : anchors[.citation])
        restoreSearchFocus()
    }

    func nativeReferenceMenu(for item: ItemRef) -> NSMenu {
        let menu = NSMenu()
        var inSection = false
        for group in referenceMenu(for: item) where !group.actions.isEmpty {
            if let label = group.label {
                menu.addItem(.sectionHeader(title: label))
            } else if inSection {
                menu.addItem(.separator())
            }
            inSection = group.label != nil
            for action in group.actions {
                let entry = PickerMenuItem(action.label, perform: action.perform)
                if let binding = action.binding {
                    entry.keyEquivalent = binding.key
                    entry.keyEquivalentModifierMask = binding.modifiers
                }
                menu.addItem(entry)
            }
        }
        return menu
    }

    /// The action carries the keys that were offered, so nothing else is saved.
    func saveCitationKeys() {
        if let intent = action(.saveCitationKeys)?.intent { send(intent) }
    }

    func runFix(_ fix: PickerFix?, target: CitationTarget? = nil) {
        switch fix {
        case .chooseLibrary: panel?.chooseLibrary()
        case .locateLibrary: panel?.chooseLibrary(locate: true)
        case .reloadLibrary: reload()
        case .clearSearch: clearSearch()
        case .chooseFormat: openFormatMenu()
        case .editLocator, .editCitation:
            if let target { edit(target) } else { edit(action(.page)?.editTarget) }
        case .openZotero: panel?.openSource()
        case .allowPaste: PermissionHelper.shared.show()
        case .allowScreenRecording: allowScreenRecording()
        case .useCopiedScreenshot: useCopiedScreenshot()
        case .allowAutomation: Self.openPrivacy("Privacy_Automation")
        case .allowFileAccess: Self.openPrivacy("Privacy_FilesAndFolders")
        case .deliverAgain: deliver()
        case .saveCitationKeys: saveCitationKeys()
        case nil: break
        }
    }

    func returnFromPopover() {
        DispatchQueue.main.async { [weak self] in
            guard let self, let panel, panel.pickerIsOpen, editing == nil, explainingFormat == nil,
                  !formatMenuOpen, !citationDetailsOpen else { return }
            if panel.isKeyWindow || NSApp.keyWindow == nil {
                if let responder = panel.firstResponder as? NSWindow, responder !== panel {
                    panel.makeFirstResponder(nil)
                }
                panel.focusSearch()
            } else if !choosingLibrary { panel.dismiss() }
        }
    }

    func openFormatMenu() {
        guard formatMode == nil, canRun(.format) else { return }
        retireReturn()
        closeEditing(refocus: false)
        closeWhyFormat(refocus: false)
        closeCitationDetails()
        formatQuery = ""
        panel?.keyboardFocus?.wrappedValue = nil
        formatMode = PickerFormatMode(store: self)
        focusSearch()
    }

    func closeFormatMenu(refocus: Bool = true) {
        guard formatMenuOpen else { return }
        closeWhyFormat(refocus: false)
        formatMode = nil
        if refocus { returnFromPopover() }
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
