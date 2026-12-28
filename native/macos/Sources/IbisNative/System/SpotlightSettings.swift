import SwiftUI

/// What outside Ibis may use each library. Spotlight and Shortcuts are separate
/// choices, since a shortcut can do more with a reference than show its title.
struct SpotlightSettings: View {
    let library: SettingsLibrary
    @State private var sources: [SpotlightLibrary] = []
    @State private var error: String?
    @State private var changing = false

    var body: some View {
        // A container that exists while empty, so the task below runs before
        // there is anything to show. On an empty Group it never ran.
        VStack(alignment: .trailing, spacing: DesignTokens.gapTight) {
            ForEach(sources, id: \.id) { source in
                Toggle(isOn: Binding(get: { source.enabled }, set: { setSpotlight(source.id, enabled: $0) })) {
                    if sources.count == 1 {
                        Text(PickerWords.text(.spotlightLibrary))
                    } else {
                        Text(PickerWords.text(.spotlightNamedLibrary, source.name))
                    }
                }
                .disabled(changing)
            }
            if !sources.isEmpty { explanation(.spotlightExplanation) }
            ForEach(sources, id: \.id) { source in
                Toggle(isOn: Binding(get: { source.shortcuts }, set: { setShortcuts(source.id, enabled: $0) })) {
                    if sources.count == 1 {
                        Text(PickerWords.text(.shortcutsLibrary))
                    } else {
                        Text(PickerWords.text(.shortcutsNamedLibrary, source.name))
                    }
                }
                .disabled(changing)
            }
            if !sources.isEmpty { explanation(.shortcutsExplanation) }
            if let error { Text(error).macTextStyle(.callout).foregroundStyle(.secondary) }
        }
        .task(id: library) {
            guard ReviewState.requested == nil else { return }
            await load()
        }
    }

    private func explanation(_ word: PickerWord) -> some View {
        Text(PickerWords.text(word))
            .macTextStyle(.callout)
            .foregroundStyle(.secondary)
    }

    @MainActor
    private func load() async {
        do {
            guard case let .spotlightLibraries(libraries) = try await MacSystemActions.running().call(.spotlightLibraries)
            else { throw LinkError.invalidFrame }
            try Task.checkCancellation()
            sources = libraries
            error = nil
        } catch let failure {
            if !Task.isCancelled { error = pickerError(failure) }
        }
    }

    @MainActor
    private func setSpotlight(_ id: LibraryId, enabled: Bool) {
        change { actions in
            try await actions.setSpotlight(id, enabled: enabled)
            actions.spotlight.refresh(using: actions, settingsChanged: true)
        }
    }

    @MainActor
    private func setShortcuts(_ id: LibraryId, enabled: Bool) {
        change { try await $0.setShortcuts(id, enabled: enabled) }
    }

    @MainActor
    private func change(_ make: @escaping @MainActor (MacSystemActions) async throws -> Void) {
        changing = true
        Task {
            defer { changing = false }
            do {
                try await make(MacSystemActions.running())
                await load()
            } catch let failure { error = pickerError(failure) }
        }
    }
}
