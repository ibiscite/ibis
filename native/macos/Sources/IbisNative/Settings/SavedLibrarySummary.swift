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

/// Settings omits the current file. Welcome keeps it in the same place.
struct FoundLibraryRows: View {
    @ObservedObject var model: SettingsModel
    @ObservedObject var libraries: LibrarySources
    var welcomeRange: Range<Int>?
    var chosen: () -> Void = {}

    var body: some View {
        let use = SettingsDeclaration.text("settings-use-found")
        let files = model.foundLibraries
        if let welcomeRange {
            ForEach(files[welcomeRange.clamped(to: files.indices)], id: \.file) { found in
                WelcomeSourceRow(title: found.name, line: found.foundIn,
                                 selected: found.file == libraries.saved?.file ? libraries.saved : nil) {
                    chosen()
                    model.apply(.chooseFile(file: found.file))
                }
                .help(found.file)
            }
        } else {
            ForEach(files.filter { $0.file != libraries.saved?.file }, id: \.file) { found in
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
}

struct WelcomeSourceRow: View {
    let title: String
    let line: String
    let selected: SettingsLibrary?
    let choose: () -> Void

    var body: some View {
        Button(action: choose) {
            HStack {
                VStack(alignment: .leading, spacing: 1) {
                    Text(title)
                    Text(line).macTextStyle(.callout).foregroundStyle(supportingInk)
                }
                Spacer()
                if let selected {
                    Text(selected.status).macTextStyle(.callout)
                    Image(systemName: "checkmark.circle.fill").foregroundStyle(.tint)
                } else {
                    Image(systemName: "chevron.forward").foregroundStyle(.tertiary)
                }
            }
            .padding(.vertical, DesignTokens.gapTight)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(selected == nil ? [] : .isSelected)
        Divider()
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
