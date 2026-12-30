import SwiftUI

/// What to add: typed text, files or a folder. The engine answers with a card.
struct AddReferenceSheet: View {
    @ObservedObject var store: HomeStore
    @FocusState private var inputFocused: Bool
    @State private var attempted = false
    @State private var paths: [URL] = []

    var body: some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
            HStack {
                Text(SettingsDeclaration.text("home-add-reference")).macTextStyle(.headline)
                Spacer()
                Text(store.overview?.name ?? "").macTextStyle(.headline).lineLimit(2)
            }
            Group {
                TextField(SettingsDeclaration.text("home-reference-input"), text: $store.referenceInput, axis: .vertical)
                    .lineLimit(3...8).focused($inputFocused)
                if store.library != nil {
                    HStack {
                        Button(SettingsDeclaration.text("home-local-import")) {
                            store.chooseIntakeFiles { paths = $0 }
                        }
                        Button(SettingsDeclaration.text("intake-folder")) {
                            store.chooseIntakeFiles(folder: true) { paths = $0 }
                        }
                    }
                    if !paths.isEmpty {
                        Text(paths.map(\.lastPathComponent).joined(separator: ", ")).lineLimit(3)
                    }
                }
            }.disabled(store.busy)
            if attempted, let message = store.messages[.library] { Text(message) }
            HStack {
                if store.busy { ProgressView().controlSize(.small) }
                Spacer()
                // The same button stops a long read, then closes the sheet.
                Button(SettingsDeclaration.text("home-cancel")) {
                    if store.busy { store.cancel() } else { store.showingSheet = false }
                }
                .keyboardShortcut(.cancelAction)
                .disabled(store.busy && store.job?.cancellable == false)
                Button(SettingsDeclaration.text("intake-review")) {
                    attempted = true
                    store.changeLibrary(.readIntake(paths: paths.map(\.path), text: store.referenceInput))
                }
                .keyboardShortcut(.defaultAction)
                .disabled(store.busy || paths.isEmpty && store.referenceInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                .anchor(.systemButton, if: ReviewState.requested != nil)
            }
        }
        .defaultFocus($inputFocused, true)
        .padding(DesignTokens.gapSection)
        .frame(width: min(712, (store.window?.contentLayoutRect.width ?? 744) - 32))
        .onPreferenceChange(AnchorFrames.self) { store.reviewSheet = $0 }
        .interactiveDismissDisabled(store.busy)
    }
}
