import SwiftUI

/// The one shortcut recorder: press it, then type the new key. Settings uses it
/// for the opening shortcut and every picker key, and Welcome for the opening one.
struct ShortcutRecorder: View {
    /// The key as menus write it, or nil when none is assigned.
    let key: String?
    let recording: Bool
    /// What the key does, as VoiceOver names the button.
    let name: String
    let record: () -> Void

    var body: some View {
        let shown = recording ? PickerWords.text(.recordShortcut) : key ?? PickerWords.text(.shortcutNotAssigned)
        Button(action: record) {
            Text(shown).monospaced(!recording && key != nil)
        }
        // A warning beside it wraps; the key stays readable.
        .fixedSize()
        .accessibilityLabel(Text(name))
        .accessibilityValue(Text(shown))
    }
}

/// The opening shortcut's recorder, in Settings and Welcome.
struct OpeningShortcutButton: View {
    @ObservedObject var shortcuts: OpeningShortcuts

    var body: some View {
        ShortcutRecorder(key: shortcuts.active?.label, recording: shortcuts.recording,
                         name: PickerWords.text(.shortcutCardChange), record: shortcuts.beginRecording)
    }
}
