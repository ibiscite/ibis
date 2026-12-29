import AppKit

/// The menu bar's Commands menu: what the window in front does with a key. System Settings and VoiceOver
/// find the keys here, and macOS moves those that a keyboard layout can't type.
@MainActor
final class CommandMenu: NSObject, NSMenuDelegate {
    private weak var picker: PickerPanel?

    init(picker: PickerPanel?) { self.picker = picker }

    func menuNeedsUpdate(_ menu: NSMenu) {
        menu.removeAllItems()
        menu.autoenablesItems = false
        for item in items(for: NSApp.keyWindow) { menu.addItem(item) }
    }

    func items(for window: NSWindow?) -> [NSMenuItem] {
        guard window?.attachedSheet == nil else { return [] }
        if let window, window === picker, let store = picker?.store {
            // The Ibis and Edit menus have these already.
            let elsewhere: Set<PickerActionId> = [.copy, .undo, .redo, .settings]
            return (store.screen?.actions ?? []).filter { !elsewhere.contains($0.id) }.compactMap { action in
                item(action.label, key: action.keys.first, enabled: store.canRun(action.id)) { store.run(action.id) }
            }
        }
        if let reader = (window as? PreviewNativeWindow)?.reader {
            return reader.menuCommands.compactMap { command in
                item(command.title, key: command.key, enabled: true) { reader.run(command.id) }
            }
        }
        if let store = (window as? HomeKeyWindow)?.store {
            let edits: Set<HomeCommand> = [.selectAll, .undoChange, .pasteReferences]
            return store.shortcuts.filter { !edits.contains($0.command) }.flatMap { shortcut -> [NSMenuItem] in
                guard shortcut.command == .showPage else {
                    return [item(shortcut.title, key: shortcut.keys.first, enabled: true) { store.run(shortcut.command) }]
                        .compactMap(\.self)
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
