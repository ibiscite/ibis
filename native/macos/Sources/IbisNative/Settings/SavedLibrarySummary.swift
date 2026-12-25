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
    }
}

/// Libraries other reference managers have open, each one click from use;
/// the chosen one drops out.
struct FoundLibraryRows: View {
    @ObservedObject var model: SettingsModel
    @ObservedObject var libraries: LibrarySources
    /// The most shown at once.
    var limit = Int.max

    var body: some View {
        let use = SettingsDeclaration.text("settings-use-found")
        ForEach(model.foundLibraries.filter { $0.file != libraries.saved?.file }.prefix(limit), id: \.file) { found in
            LabeledContent {
                Button(use) { model.apply(.chooseFile(file: found.file)) }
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

/// The quiet line for someone who wants to collect and organize papers.
struct LibraryManagerLine: View {
    let manager: SettingsManagerLine

    var body: some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
            Text(manager.line).foregroundStyle(supportingInk)
            if let url = URL(string: manager.url) { Link(manager.link, destination: url) }
        }
        .macTextStyle(.callout)
    }
}
