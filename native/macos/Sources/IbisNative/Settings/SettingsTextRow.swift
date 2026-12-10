import SwiftUI

/// A free-text setting, saved when Return is pressed or focus leaves it.
/// Only the Unpaywall email declares one today.
struct SettingsTextRow<Label: View>: View {
    let saved: String
    let placeholder: String
    let submit: (String) -> Void
    @ViewBuilder let label: () -> Label
    @State private var text = ""
    @FocusState private var focused: Bool

    var body: some View {
        LabeledContent {
            TextField(placeholder, text: $text)
                .textFieldStyle(.roundedBorder)
                .frame(maxWidth: MacLayout.settingsFieldWidth)
                .focused($focused)
                .onSubmit(save)
                .onChange(of: focused) { _, now in if !now { save() } }
        } label: { label() }
        .onAppear { text = saved }
        .onChange(of: saved) { _, now in if !focused { text = now } }
    }

    private func save() {
        if text != saved { submit(text) }
    }
}
