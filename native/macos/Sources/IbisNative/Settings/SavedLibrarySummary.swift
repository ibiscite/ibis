import SwiftUI

/// The saved library as the engine describes it: its name and one status line.
struct SavedLibrarySummary: View {
    @ObservedObject var libraries: LibrarySources

    var body: some View {
        Group {
            if let saved = libraries.saved {
                source(name: saved.name, detail: saved.status)
            } else {
                Text(PickerWords.text(.noLibrarySelected))
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func source(name: String, detail: String) -> some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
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
    /// The most shown at once.
    var limit = Int.max

    var body: some View {
        let use = SettingsDeclaration.text("settings-use-found")
        ForEach(model.foundLibraries.filter { $0.file != libraries.saved?.file }.prefix(limit), id: \.file) { found in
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
