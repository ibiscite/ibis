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
        guard !isOpening, !isDelivering, !isSearchingScreen, action(id)?.enabled == true else { return false }
        return switch id {
        case .focusFooter: searchField?.hasFocus == true
        case .format: !isChangingFormat
        case .whyFormat: settled && !isChangingFormat
        case .referenceList: settled && !isChangingFormat && !choosingForHome
        case .addReference: settled && !inPalette
        case .chooseLibrary, .locateLibrary: !choosingLibrary
        case .lookupOnline, .enableOnlineLookup, .retractionCheck, .findFreeCopy, .deadLinkCheck, .archiveLink, .saveArchiveLink,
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

    @discardableResult
    func run(_ command: PickerCommand, repeating: Bool = false) -> Bool {
        if command == .undo, libraryUndo != nil {
            if !repeating { undoLibraryChoice() }
            return true
        }
        guard canRun(command) else { return false }
        if repeating { return true }
        if [.page, .toggle, .actions].contains(command), NSApp?.currentEvent?.type == .keyDown {
            reportInput(command, mouse: false)
        }
        if let notice = engineNotice, notice.command == command {
            actOnNotice(notice)
            return true
        }
        switch command {
        case .focusFooter: moveKeyboardFocus(to: canHoldFocus(.delivery, focused: nil) ? .delivery : .actions)
        case .clearSearch: clearSearch()
        case .searchFromScreen: searchFromScreen()
        case .respondToNotice: return false
        case .dismissNotice: if let notice = engineNotice { dismissNotice(notice) }
        case .toggle: toggleHighlighted()
        case .page: edit(focusedEdit ?? action(command)?.editTarget)
        case .citationDetails: openCitationDetails()
        case .peek:
            togglePeek()
            panel?.focusPeekWhenReady()
        case .format: openFormatMenu()
        case .whyFormat: openWhyFormat()
        case .startOver: startOver()
        case .reopenLast:
            send(.reopenLast)
            focusSearch()
        case .rowMenu: openRowMenu()
        case .library: choosePickerLibrary()
        case .addReference:
            if query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { panel?.addReference?() }
            else { return beginLookup(.lookupText(text: query)) }
        case .citedSinceOpening: panel?.openCited?()
        case .keepOpen: toggleKeepOpen()
        case .resetPosition: panel?.resetPosition()
        case .openIbisWindow: panel?.openHome?([])
        case .verifyCitations: panel?.checkClipboardCitations?()
        case .shareReferences:
            guard settled else { return false }
            panel?.openHomeDraft?(citation.map { HomeReference(item: $0.row.id, title: $0.row.title) })
        case .openSource: panel?.openSource()
        case .locateLibrary: panel?.chooseLibrary(locate: true)
        case .chooseLibrary: choosePickerLibrary()
        case .reload: reload()
        case .largerText: changeSize(1)
        case .smallerText: changeSize(-1)
        case .resetTextSize: resetSize()
        case .settings: panel?.openSettings?()
        case .actions:
            if inPalette { send(.closePalette) }
            else { send(.openPalette(target: focusedEdit)) }
            focusSearch()
        case .keyboardHelp: keyboardHelpOpen.toggle()
        case .practice: startPractice()
        case .openReference, .openAtPage, .revealInZotero, .quickLookPdf,
             .keepOrder, .undo, .redo, .sortRelevance, .sortYear, .sortDateAdded, .largerPicker,
             .lookupOnline, .retractionCheck, .findFreeCopy, .deadLinkCheck, .archiveLink, .saveArchiveLink,
             .addLookupBibtex, .addLookupZotero, .undoLookup:
            guard let intent = action(command)?.intent else { return false }
            send(intent)
        case .enableOnlineLookup: send(.online(command: command))
        case .copyOnlineResult:
            if let notice = engineNotice, notice.kind == .onlineResult {
                return copyText(notice.text)
            }
        case .wordBibliography, .wordRefresh, .wordRestyle:
            // The command works on Word's document, so the picker gives Word back the keyboard.
            let format = state?.format
            dismiss()
            WordPane.shared.document(command, format: format) { NoticeHUD.shared.show($0) }
        case .copy: deliver(copyOnly: true)
        case .deliverBibliography: deliverBibliography()
        case .deliver: deliver()
        case .referenceList: send(.referenceList)
        case .allowPaste: PermissionHelper.shared.show()
        case .allowFileAccess: Self.openPrivacy("Privacy_FilesAndFolders")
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
        guard inPalette else { return false }
        if let row {
            guard state?.query == query, rows.contains(where: { $0.id == row }) else { return true }
        }
        send(.runPalette(item: row))
        return true
    }

    /// The one executor for what an engine reply asks: run a command as its key would,
    /// copy, open a link or file at its page, Quick Look, reveal, or save a copy.
    func performEffect(_ effect: PickerEffect) {
        // A command reports its own outcome, as when its key runs it.
        if case .run(let action) = effect {
            run(action)
            return
        }
        if case let .preview(reference, printed) = effect {
            panel?.openPreview?(PreviewOpenRequest(target: .item(reference), printed: printed))
            return
        }
        let succeeded = switch effect {
        case .run, .preview: true
        case .copy(let text): copyText(text)
        case .copyCitation(let content): copyCitation(content)
        case let .open(page, uri): openPickerLink(uri, at: page)
        case .quickLook(let uris): panel?.showQuickLook(uris) ?? false
        case .reveal(let uri):
            URL(string: uri).map { file in
                guard file.isFileURL else { return false }
                NSWorkspace.shared.activateFileViewerSelecting([file])
                return true
            } ?? false
        case .saveCopy(let item, let name): saveCopy(of: item, suggesting: name)
        }
        if !succeeded { reportFailedAction() }
    }

    private func copyCitation(_ content: PickerDragResult) -> Bool {
        let item = NSPasteboardItem()
        item.setString(content.text, forType: .string)
        if let html = content.html { item.setString(html, forType: .html) }
        if let rtf = content.rtf { item.setData(Data(rtf.utf8), forType: .rtf) }
        let board = NSPasteboard.general
        board.clearContents()
        guard board.writeObjects([item]) else { return false }
        if showCopyReceipt {
            didReceiveDelivery?(PickerWords.text(.copiedPaste), .copied(reason: nil), showCopiedText ? content.text : nil)
        }
        return true
    }

    private func openPickerLink(_ uri: String, at page: UInt64?) -> Bool {
        guard let url = URL(string: uri) else { return false }
        if url.isFileURL, let page, var target = URLComponents(url: url, resolvingAgainstBaseURL: false) {
            target.fragment = "page=\(page)"
            return target.url.map(openExternal) ?? false
        }
        return openExternal(url)
    }

    /// The save panel asks before replacing a file; the engine then copies.
    private func saveCopy(of item: ItemRef, suggesting name: String) -> Bool {
        guard let panel else { return false }
        let save = NSSavePanel()
        save.nameFieldStringValue = name
        save.canCreateDirectories = true
        save.beginSheetModal(for: panel) { [weak self] response in
            if response == .OK, let path = save.url?.path {
                self?.send(.savePdfCopy(destination: path, item: item))
            }
        }
        return true
    }

    typealias ReferenceAction = (label: String, perform: () -> Void)
    typealias ReferenceGroup = (label: String?, actions: [ReferenceAction])

    func referenceMenu(for item: ItemRef) -> [ReferenceGroup] {
        guard let menu = screen?.rowMenus.first(where: { $0.items.contains(item) }),
              let revision = state?.revision else { return [] }
        let current = { [weak self] in
            guard let self, self.settled, !self.inPalette, self.state?.revision == revision else { return false }
            return self.screen?.rowMenus.contains { $0.items.contains(item) } == true
        }
        let actions: [ReferenceAction] = menu.actions.compactMap { id in
            guard let action = self.action(id), action.enabled else { return nil }
            let label = id == .toggle && screen?.rowMenuTarget != item
                ? PickerWords.text(isAdded(item) ? .remove : .add) : action.label
            if id == .page && action.editTarget?.item != item { return nil }
            return (label, { [weak self] in
                guard let self, current() else { return }
                switch id {
                case .toggle: self.toggle(item)
                case .page: self.edit(action.editTarget)
                case .peek: self.togglePeek(item)
                default: self.run(id)
                }
            })
        }
        var groups: [ReferenceGroup] = [(nil, actions)]
        for group in menu.groups {
            var commands: [ReferenceAction] = group.commands.map { command in
                (command.label, { [weak self] in
                    guard current() else { return }
                    self?.send(.rowAction(action: command.id, item: item))
                })
            }
            if group.commands.contains(where: { $0.id == .revealPdf }), offersReferenceFile(item) {
                commands.append((PickerWords.text(.copyFile), { [weak self] in
                    if current() { self?.shareReferenceFile(item, copy: true) }
                }))
                commands.append((PickerWords.text(.windowShare), { [weak self] in
                    if current() { self?.shareReferenceFile(item, copy: false) }
                }))
            }
            groups.append((group.label, commands))
        }
        return groups
    }

    private func shareReferenceFile(_ item: ItemRef, copy: Bool) {
        let changeCount = copy ? NSPasteboard.general.changeCount : nil
        Task {
            do {
                let file = try await referenceFile(item)
                if let changeCount {
                    guard NSPasteboard.general.changeCount == changeCount else { return }
                    if FileSharingPicker.copy(file) {
                        NoticeHUD.shared.show(PickerWords.text(.copiedPaste), kind: .copy, animate: smallSurprises)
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
        let menu = NSMenu()
        for group in referenceMenu(for: item) {
            let target: NSMenu
            if let label = group.label {
                let parent = menu.addItem(withTitle: label, action: nil, keyEquivalent: "")
                target = NSMenu(title: label)
                parent.submenu = target
            } else {
                target = menu
            }
            for action in group.actions {
                target.addItem(PickerMenuItem(action.label, perform: action.perform))
            }
        }
        panel?.popUp(menu, at: highlight == item ? anchors[.selectedRow] : anchors[.citation])
        restoreSearchFocus()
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
