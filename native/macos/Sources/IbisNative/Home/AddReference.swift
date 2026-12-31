import SwiftUI

/// What to add: typed text, files or a folder. The engine answers with a card.
struct AddReferenceSheet: View {
    @ObservedObject var store: HomeStore
    @FocusState private var inputFocused: Bool
    @State private var attempted = false
    @State private var paths: [URL] = []

    var body: some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapGroup) {
            HStack(alignment: .firstTextBaseline) {
                Text(SettingsDeclaration.text("home-add-reference"))
                    .macTextStyle(.title2).fontWeight(.semibold)
                    .accessibilityAddTraits(.isHeader)
                    .layoutPriority(1)
                Spacer()
                if let name = store.overview?.name {
                    Label(name, systemImage: "books.vertical")
                        .foregroundStyle(supportingInk).lineLimit(1).truncationMode(.middle).help(name)
                }
            }
            Group {
                TextField(SettingsDeclaration.text("home-reference-input"), text: $store.referenceInput, axis: .vertical)
                    .lineLimit(4...8).focused($inputFocused)
                    .autocorrectionDisabled()
                if store.library != nil {
                    HStack(spacing: DesignTokens.gapRelated) {
                        Button(SettingsDeclaration.text("home-local-import"), systemImage: "doc.badge.plus") {
                            store.chooseIntakeFiles(append)
                        }
                        Button(SettingsDeclaration.text("intake-folder"), systemImage: "folder") {
                            store.chooseIntakeFiles(folder: true, append)
                        }
                    }
                }
                if !paths.isEmpty {
                    ViewThatFits(in: .vertical) {
                        if paths.count <= 4 { selectedFiles.fixedSize(horizontal: false, vertical: true) }
                        ScrollView { selectedFiles }
                    }
                    .frame(maxHeight: MacLayout.codePreviewHeight)
                }
            }.disabled(store.busy)
            if attempted, let message = store.messages[.library] {
                Label(message, systemImage: "exclamationmark.triangle").textSelection(.enabled)
            }
            Divider()
            HStack {
                if store.busy {
                    ProgressView().controlSize(.small)
                    if let status = store.job?.status { Text(status).foregroundStyle(supportingInk).lineLimit(2) }
                }
                Spacer()
                // The same button stops a long read, then closes the sheet.
                Button(SettingsDeclaration.text("home-cancel")) {
                    if store.busy { store.cancel() } else { store.showingSheet = false }
                }
                .keyboardShortcut(.cancelAction)
                .disabled(store.busy && store.job?.cancellable != true)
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
        .frame(width: min(MacLayout.sheetSize.width, (store.window?.contentLayoutRect.width ?? MacLayout.homeSize.width) - 2 * DesignTokens.gapSection))
        .onChange(of: paths) { attempted = false }
        .onChange(of: store.referenceInput) { attempted = false }
        .onPreferenceChange(AnchorFrames.self) { store.reviewSheet = $0 }
        .interactiveDismissDisabled(store.busy)
    }

    private func append(_ picked: [URL]) {
        var seen = Set(paths)
        paths.append(contentsOf: picked.filter { seen.insert($0).inserted })
    }

    private var selectedFiles: some View {
        SteadyStack(count: paths.count, spacing: DesignTokens.gapRelated) {
            ForEach(paths, id: \.self) { url in
                HStack(spacing: DesignTokens.gapRelated) {
                    Text(verbatim: url.lastPathComponent).lineLimit(1).truncationMode(.middle)
                        .layoutPriority(1)
                    Text(verbatim: url.deletingLastPathComponent().path)
                        .macTextStyle(.callout).foregroundStyle(supportingInk).lineLimit(1).truncationMode(.middle)
                    Spacer()
                    Button(SettingsDeclaration.text("session-remove"), systemImage: "xmark.circle") {
                        paths.removeAll { $0 == url }
                    }
                    .labelStyle(.iconOnly).buttonStyle(.borderless)
                    .accessibilityValue(url.path)
                }
                .help(url.path)
            }
        }
    }
}
