import AppKit
import SwiftUI

/// The one keycap: the help window, the hold-⌘ hints and Commands all draw keys with it.
struct PickerKeycap: View {
    @Environment(\.pickerLayout) private var scale
    @Environment(\.accessibilityReduceTransparency) private var solid
    @Environment(\.colorSchemeContrast) private var contrast
    let glyph: String
    var selected = false
    /// The cap's fill on glass, and the shade it takes on a selected row; the
    /// review pictures check the glyph's contrast on both.
    private static let fill = 0.72
    private static let selectedShade = 0.32

    var body: some View {
        // A step below the text beside it, so the cap reads as a key and not a word.
        Text(verbatim: glyph)
            .font(scale.font(.subheadline).weight(.medium))
            .foregroundStyle(MacLayout.selectionInk(selected, otherwise: Color(nsColor: .labelColor)))
            .padding(.horizontal, scale.tightSpacing)
            .frame(minWidth: scale.keyMinWidth)
            .background(selected ? .black.opacity(Self.selectedShade)
                            : Color(nsColor: .textBackgroundColor).opacity(solid ? 1 : Self.fill), in: cap)
            .overlay { if contrast == .increased { cap.strokeBorder(Color(nsColor: .separatorColor)) } }
            .fixedSize()
            .accessibilityHidden(true)
    }

    private var cap: RoundedRectangle { .rect(cornerRadius: DesignTokens.radiusSmall, style: .continuous) }
}

extension View {
    /// Holding Command badges a control's corner with its key, so no control moves
    /// and no empty space waits beside it.
    func pickerKeyHint(_ key: PickerActionKey?, shown: Bool) -> some View {
        overlay(alignment: .topTrailing) {
            if shown, let key {
                PickerKeycap(glyph: key.glyph).offset(x: DesignTokens.gapRelated, y: -DesignTokens.gapRelated)
                    .allowsHitTesting(false)
            }
        }
    }
}

/// The shell translates an engine key chord into AppKit's key equivalent.
struct PickerActionKey {
    let key: String
    let modifiers: NSEvent.ModifierFlags
    private let label: String

    init?(_ chord: PickerKeyChord?) {
        guard let chord else { return nil }
        let name = chord.key
        let equivalent = switch name {
        case "Tab": ("\t", "⇥")
        case "Return": ("\r", "↩")
        case "Escape": ("\u{1b}", "esc")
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
        default: (name, name.uppercased())
        }
        if name.first == "F", let number = UInt32(name.dropFirst()), (1...24).contains(number),
           let scalar = UnicodeScalar(UInt32(NSF1FunctionKey) + number - 1) {
            key = String(scalar)
        } else {
            key = equivalent.0
        }
        label = equivalent.1
        modifiers = chord.modifiers.reduce(into: []) { flags, modifier in
            switch modifier {
            case .control: flags.insert(.control)
            case .alt: flags.insert(.option)
            case .shift: flags.insert(.shift)
            case .command: flags.insert(.command)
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
        guard key == normalized else { return false }
        // The engine leaves Shift out of a symbol key, as the symbol already says
        // whether Shift typed it: Control and Shift and = arrive as Control and +.
        return isSymbol ? modifiers.subtracting(.shift) == pressed.subtracting(.shift) : modifiers == pressed
    }

    private var isSymbol: Bool {
        guard key.count == 1, let scalar = key.unicodeScalars.first else { return false }
        return (0x21...0x7e).contains(scalar.value) && !CharacterSet.alphanumerics.contains(scalar)
    }
}

extension PickerKeyChord {
    /// The engine's words for the chord, such as `Control++`, for VoiceOver to read.
    var words: String {
        let names: [KeyModifier: String] = [.control: "Control", .alt: "Alt", .shift: "Shift", .command: "Command"]
        return (modifiers.compactMap { names[$0] } + [key]).joined(separator: "+")
    }
}

extension NSEvent {
    /// The number printed on the pressed key of the number row, where a layout such as French types a symbol there.
    var numberKey: Int? {
        [18: 1, 19: 2, 20: 3, 21: 4, 23: 5, 22: 6, 26: 7, 28: 8, 25: 9][keyCode]
    }

    /// The character a shortcut is read from. A Russian, Greek or Arabic layout
    /// types no Latin letter, so its key is read as the layout types it with
    /// Command held, as the system reads menu shortcuts.
    var shortcutCharacter: String? {
        let typed = charactersIgnoringModifiers
        guard specialKey == nil, let typed, !typed.isEmpty, !typed.allSatisfy(\.isASCII),
              !modifierFlags.intersection([.command, .option, .control]).isEmpty,
              let latin = characters(byApplyingModifiers: modifierFlags.intersection(.shift).union(.command)),
              latin.count == 1, latin.allSatisfy(\.isASCII) else { return typed }
        return latin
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
        } else if let typed = event.shortcutCharacter?.lowercased(), typed.count == 1,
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
