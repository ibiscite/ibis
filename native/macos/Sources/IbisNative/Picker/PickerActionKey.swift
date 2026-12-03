import AppKit

/// The shell translates an engine binding into AppKit's key equivalent.
struct PickerActionKey {
    let key: String
    let modifiers: NSEvent.ModifierFlags

    init?(_ binding: String?) {
        guard let binding else { return nil }
        var parts = binding.split(separator: "+")
        guard let name = parts.popLast() else { return nil }
        key = switch name {
        case "Tab": "\t"
        case "Return": "\r"
        case "Escape": "\u{1b}"
        case "Backspace": "\u{7f}"
        default: String(name)
        }
        modifiers = parts.reduce(into: []) { flags, part in
            switch part {
            case "Control": flags.insert(.control)
            case "Option": flags.insert(.option)
            case "Shift": flags.insert(.shift)
            case "Command": flags.insert(.command)
            default: break
            }
        }
    }

    var glyph: String {
        let prefix = [(NSEvent.ModifierFlags.control, "⌃"), (.option, "⌥"), (.shift, "⇧"), (.command, "⌘")]
            .filter { modifiers.contains($0.0) }.map(\.1).joined()
        let label = switch key {
        case "\t": "⇥"
        case "\r": "↩"
        case "\u{1b}": "⎋"
        case "\u{7f}": "⌫"
        default: key.uppercased()
        }
        return prefix + label
    }

    /// A help tag names the command's key as a menu would, after its title.
    static func help(_ title: String, glyph: String?) -> String {
        glyph.map { "\(title) \($0)" } ?? title
    }

    func matches(_ character: String?, modifiers pressed: NSEvent.ModifierFlags) -> Bool {
        if key == "=", modifiers == [.command], character == "+" || character == "=" {
            return pressed == [.command] || pressed == [.command, .shift]
        }
        let normalized = character == "\u{19}" ? "\t" : character
        return key == normalized && modifiers == pressed
    }
}
