import AppKit

/// The menu bar's Commands menu: what the window in front does with a key. System Settings and VoiceOver
/// find the keys here, and macOS moves those that a keyboard layout can't type.
@MainActor
final class CommandMenu: NSObject, NSMenuDelegate {
    private weak var picker: CitationWindow?

    init(picker: CitationWindow?) { self.picker = picker }

    func menuNeedsUpdate(_ menu: NSMenu) {
        menu.removeAllItems()
        menu.autoenablesItems = false
        for item in items(for: NSApp.keyWindow) { menu.addItem(item) }
    }

    func items(for window: NSWindow?) -> [NSMenuItem] {
        guard window?.attachedSheet == nil else { return [] }
        if let window, window === picker, let store = picker?.store {
            guard let scene = store.scene else { return [] }
            return scene.buttons.compactMap { button in
                item(button.label, key: button.keys.first, enabled: button.off == nil) {
                    store.press(.button(id: button.id, on: nil), on: scene)
                }
            }
        }
        if let reader = (window as? PreviewNativeWindow)?.reader {
            return reader.menuCommands.compactMap { command in
                item(command.title, key: command.key, enabled: true) { reader.run(command.id) }
            }
        }
        if let store = (window as? HomeKeyWindow)?.store {
            // The Edit menu has these keys already. A key of the person's own is listed here.
            let edits: [HomeCommand: String] = [.selectAll: "a", .undoChange: "z", .pasteReferences: "v"]
            return store.shortcuts.flatMap { shortcut -> [NSMenuItem] in
                guard shortcut.command == .showPage else {
                    let binding = PickerActionKey(shortcut.keys.first)
                    if let edit = edits[shortcut.command], binding?.key == edit, binding?.modifiers == .command { return [] }
                    return [item(shortcut.title, key: shortcut.keys.first, enabled: true) { [weak window] in
                        store.run(shortcut.command, typing: window?.firstResponder is NSTextView)
                    }].compactMap(\.self)
                }
                return zip(store.model?.sections ?? [], shortcut.keys).enumerated().compactMap { index, page in
                    item(page.0.title, key: page.1, enabled: true) { store.run(.showPage, at: index) }
                }
            }
        }
        return []
    }

    private func item(_ title: String, key: PickerKeyChord?, enabled: Bool, perform: @escaping () -> Void) -> NSMenuItem? {
        guard let key, !["Return", "Tab", "Escape"].contains(key.key), let binding = PickerActionKey(key) else { return nil }
        let item = PickerMenuItem(title, perform: perform)
        item.keyEquivalent = binding.key
        item.keyEquivalentModifierMask = binding.modifiers
        item.isEnabled = enabled
        return item
    }
}
