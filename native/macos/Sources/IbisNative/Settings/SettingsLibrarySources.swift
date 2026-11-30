import SwiftUI

/// A launch override and the library that will open next time can coexist.
struct SettingsLibrarySources: View {
    let saved: SettingsLibrary?
    let session: URL?
    let problem: String?
    let savedTitle: String
    let sessionTitle: String

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if let session {
                source(sessionTitle, name: session.lastPathComponent)
            }
            if let saved {
                source(savedTitle, name: saved.name, detail: savedDetail(saved))
            } else if session == nil {
                source(PickerWords.text(.noLibrarySelected), detail: PickerWords.text(.chooseHint))
            }
            if let problem { Text(problem).foregroundStyle(.secondary) }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func savedDetail(_ library: SettingsLibrary) -> String? {
        if library.missing { return PickerWords.text(.libraryMissing, library.name) }
        return library.file.map { ($0 as NSString).abbreviatingWithTildeInPath }
    }

    private func source(_ title: String, name: String? = nil, detail: String? = nil) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(title).fontWeight(.medium)
            if let name { Text(name) }
            if let detail {
                Text(detail)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
        }
        .accessibilityElement(children: .combine)
    }
}
