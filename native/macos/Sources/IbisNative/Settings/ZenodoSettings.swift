import SwiftUI

struct ZenodoSettings: View {
    let tokens: any ZenodoTokenStore
    @State private var entry = ""
    @State private var stored = false
    @State private var problem: String?

    private static let applications = URL(string: "https://zenodo.org/account/settings/applications")!

    var body: some View {
        Section {
            SecureField(PickerWords.text(.zenodoToken), text: $entry)
            HStack {
                if stored {
                    Text(PickerWords.text(.zenodoTokenSaved)).foregroundStyle(.secondary)
                    Button(PickerWords.text(.settingsWordRemove), role: .destructive) { remove() }
                }
                Spacer()
                Button(PickerWords.text(.zenodoSaveToken)) {
                    save()
                }
                .disabled(entry.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
            if let problem { Text(problem).foregroundStyle(.secondary) }
        } footer: {
            Link(PickerWords.text(.zenodoTokenHelp), destination: Self.applications)
        }
        .onAppear {
            do { stored = try tokens.containsToken() }
            catch { problem = PickerWords.text(.settingsReadFailed) }
        }
        .onDisappear { entry = "" }
    }

    private func save() {
        do {
            try Self.saveEntry(&entry, in: tokens)
            stored = true
            problem = nil
        } catch { problem = PickerWords.text(.settingsSaveFailed) }
    }

    static func saveEntry(_ entry: inout String, in tokens: any ZenodoTokenStore) throws {
        let token = entry.trimmingCharacters(in: .whitespacesAndNewlines)
        entry = ""
        guard !token.isEmpty else { throw CocoaError(.fileWriteUnknown) }
        try tokens.saveToken(token)
    }

    private func remove() {
        entry = ""
        do {
            try tokens.removeToken()
            stored = false
            problem = nil
        } catch { problem = PickerWords.text(.settingsSaveFailed) }
    }
}
