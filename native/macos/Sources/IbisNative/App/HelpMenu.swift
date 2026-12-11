import AppKit

/// Help as the engine declares it for every system: the same items, order and
/// words as the Windows and GNOME menus. The Help menu and the menu bar
/// item's Help submenu both list it.
enum HelpMenu {
    static func add(to menu: NSMenu, target: AnyObject, action: Selector) {
        for help in SettingsDeclaration.help {
            if help.groupStart, !menu.items.isEmpty { menu.addItem(.separator()) }
            let item = NSMenuItem(title: SettingsDeclaration.text(help.label), action: action, keyEquivalent: "")
            item.target = target
            item.representedObject = help
            menu.addItem(item)
        }
    }
}
