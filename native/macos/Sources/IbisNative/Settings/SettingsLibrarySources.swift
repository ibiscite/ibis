import SwiftUI

/// A launch override and the library that will open next time can coexist.
struct SettingsLibrarySources: View {
    @ObservedObject var libraries: LibrarySources

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if let file = libraries.sessionFile {
                let session = libraries.sessionLibrary
                let condition = if let observed = libraries.sessionCondition { detail(for: observed) }
                                else { PickerWords.text(.settingsSourceUnchecked) }
                source(PickerWords.text(.settingsSessionSource), name: session?.name ?? file.lastPathComponent,
                       path: file.path, detail: condition)
            }
            if let saved = libraries.saved {
                source(PickerWords.text(.settingsSavedSource), name: saved.name, path: saved.file,
                       detail: detail(for: libraries.savedCondition))
            } else if libraries.sessionFile == nil {
                source(PickerWords.text(.noLibrarySelected), detail: PickerWords.text(.chooseHint))
            }
            if let problem = libraries.replacementProblem { Text(problem).foregroundStyle(NativeInk.quietText) }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func detail(for condition: PickerLibraryCondition?) -> String? {
        switch condition {
        case .ready, nil: nil
        case .missing: PickerWords.text(.settingsSourceMissing)
        case .unreadable: PickerWords.text(.settingsSourceUnreadable)
        }
    }

    private func source(_ title: String, name: String? = nil, path: String? = nil, detail: String? = nil) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(title).fontWeight(.medium)
            if let name { Text(name) }
            Group {
                if let path {
                    Text(verbatim: (path as NSString).abbreviatingWithTildeInPath)
                        .fixedSize(horizontal: false, vertical: true)
                }
                if let detail { Text(detail) }
            }
            .font(.callout)
            .foregroundStyle(NativeInk.quietText)
        }
        .foregroundStyle(NativeInk.labelText)
        .accessibilityElement(children: .combine)
    }
}
