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
        VStack(alignment: .leading, spacing: MacLayout.tightSpacing) {
            Text(name).fontWeight(.medium)
            Text(detail)
                .macTextStyle(.callout)
                .foregroundStyle(supportingInk)
        }
        .accessibilityElement(children: .combine)
        .accessibilityLabel { label in
            VStack {
                label
                if let message = libraries.replacementMessage { Text(verbatim: message) }
            }
        }
    }
}

/// Libraries other reference managers have open, each one click from use;
/// the chosen one drops out.
struct FoundLibraryRows: View {
    @ObservedObject var model: SettingsModel
    @ObservedObject var libraries: LibrarySources
    var chosen: () -> Void = {}

    var body: some View {
        let use = SettingsDeclaration.text("settings-use-found")
        ForEach(model.foundLibraries.filter { $0.file != libraries.saved?.file }, id: \.file) { found in
            LabeledContent {
                Button(use) { model.apply(.chooseFile(file: found.file), afterSaving: chosen) }
                    .accessibilityLabel("\(use) \(found.name)")
                    .disabled(model.busy || libraries.isReplacing)
            } label: {
                Text(found.name)
                Text(found.foundIn)
            }
            .help(found.file)
        }
    }
}
