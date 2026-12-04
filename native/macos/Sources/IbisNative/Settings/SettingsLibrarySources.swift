import SwiftUI

/// The saved library as the engine describes it: its name and one status line.
struct SettingsLibrarySources: View {
    @ObservedObject var libraries: LibrarySources

    var body: some View {
        Group {
            if let saved = libraries.saved {
                source(name: saved.name, detail: saved.status)
            } else {
                source(name: PickerWords.text(.noLibrarySelected), detail: PickerWords.text(.chooseHint))
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func source(name: String, detail: String) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(name).fontWeight(.medium)
            Text(detail)
                .font(.callout)
                .foregroundStyle(NativeInk.quietText)
        }
        .foregroundStyle(NativeInk.labelText)
        .accessibilityElement(children: .combine)
        .accessibilityLabel { label in
            VStack {
                label
                if let message = libraries.replacementMessage { Text(verbatim: message) }
            }
        }
    }
}
