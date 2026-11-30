import SwiftUI

/// A launch override and the library that will open next time can coexist.
struct SettingsLibrarySources: View {
    let saved: SettingsLibrary?
    let session: SettingsSessionLibrary?
    let problem: String?
    let savedTitle: String
    let sessionTitle: String

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if let session {
                source(sessionTitle, name: session.name, path: session.file.path, detail: session.detail)
            }
            if let saved {
                source(savedTitle, name: saved.name, path: saved.file,
                       detail: saved.missing ? PickerWords.text(.settingsSourceMissing) : nil)
            } else if session == nil {
                source(PickerWords.text(.noLibrarySelected), detail: PickerWords.text(.chooseHint))
            }
            if let problem { Text(problem).foregroundStyle(.secondary) }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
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
            .foregroundStyle(.secondary)
        }
        .accessibilityElement(children: .combine)
    }
}

/// The picker projects a condition only after it has opened this file.
struct SettingsSessionLibrary {
    let file: URL
    let library: PickerLibrary?

    var name: String { library?.name ?? file.lastPathComponent }

    var detail: String? {
        switch library?.condition {
        case .ready?: nil
        case .missing?: PickerWords.text(.settingsSourceMissing)
        case .unreadable?: PickerWords.text(.settingsSourceUnreadable)
        case nil: PickerWords.text(.settingsSourceUnchecked)
        }
    }

    var summary: String {
        detail.map { "\(name) · \($0)" } ?? name
    }
}
