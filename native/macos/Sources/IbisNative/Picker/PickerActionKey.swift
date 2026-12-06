import AppKit

/// The shell translates an engine binding into AppKit's key equivalent.
struct PickerActionKey {
    let key: String
    let modifiers: NSEvent.ModifierFlags
    private let label: String

    init?(_ binding: String?) {
        guard let binding else { return nil }
        var parts = binding.split(separator: "+")
        guard let name = parts.popLast() else { return nil }
        let equivalent = switch name {
        case "Tab": ("\t", "⇥")
        case "Return": ("\r", "↩")
        case "Escape": ("\u{1b}", "⎋")
        case "Backspace": ("\u{7f}", "⌫")
        case "Delete": ("\u{f728}", "⌦")
        case "Space": (" ", "␣")
        case "Up": ("\u{f700}", "↑")
        case "Down": ("\u{f701}", "↓")
        case "Left": ("\u{f702}", "←")
        case "Right": ("\u{f703}", "→")
        case "Home": ("\u{f729}", "↖")
        case "End": ("\u{f72b}", "↘")
        case "PageUp": ("\u{f72c}", "⇞")
        case "PageDown": ("\u{f72d}", "⇟")
        default: (String(name), name.uppercased())
        }
        if name.first == "F", let number = UInt32(name.dropFirst()), (1...24).contains(number),
           let scalar = UnicodeScalar(UInt32(NSF1FunctionKey) + number - 1) {
            key = String(scalar)
        } else {
            key = equivalent.0
        }
        label = equivalent.1
        modifiers = parts.reduce(into: []) { flags, part in
            switch part {
            case "Control": flags.insert(.control)
            case "Option", "Alt": flags.insert(.option)
            case "Shift": flags.insert(.shift)
            case "Command": flags.insert(.command)
            default: break
            }
        }
    }

    var glyph: String {
        let prefix = [(NSEvent.ModifierFlags.control, "⌃"), (.option, "⌥"), (.shift, "⇧"), (.command, "⌘")]
            .filter { modifiers.contains($0.0) }.map(\.1).joined()
        return prefix + label
    }

    func matches(_ character: String?, modifiers pressed: NSEvent.ModifierFlags) -> Bool {
        if key == "=", modifiers == [.command], character == "+" || character == "=" {
            return pressed == [.command] || pressed == [.command, .shift]
        }
        let normalized = character == "\u{19}" ? "\t" : character
        return key == normalized && modifiers == pressed
    }
}

extension PickerActionKey {
    /// The engine's words for a pressed key: modifiers as `Control`, `Alt`,
    /// `Shift`, `Command`, then the key. Nil for a modifier alone.
    static func binding(for event: NSEvent) -> String? {
        let named: [UInt16: String] = [
            36: "Return", 76: "Return", 48: "Tab", 51: "Backspace", 117: "Delete", 49: "Space", 53: "Escape",
            126: "Up", 125: "Down", 123: "Left", 124: "Right", 115: "Home", 119: "End", 116: "PageUp",
            121: "PageDown", 122: "F1", 120: "F2", 99: "F3", 118: "F4", 96: "F5", 97: "F6", 98: "F7",
            100: "F8", 101: "F9", 109: "F10", 103: "F11", 111: "F12",
        ]
        let key: String
        if let name = named[event.keyCode] {
            key = name
        } else if let typed = event.charactersIgnoringModifiers?.lowercased(), typed.count == 1,
                  let scalar = typed.unicodeScalars.first, scalar.isASCII, !CharacterSet.controlCharacters.contains(scalar) {
            key = typed
        } else {
            return nil
        }
        let flags = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        let modifiers = [(NSEvent.ModifierFlags.control, "Control"), (.option, "Alt"), (.shift, "Shift"),
                         (.command, "Command")].filter { flags.contains($0.0) }.map(\.1)
        return (modifiers + [key]).joined(separator: "+")
    }
}
