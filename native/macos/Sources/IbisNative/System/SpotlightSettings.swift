import SwiftUI

struct SpotlightSettings: View {
    let library: SettingsLibrary
    @State private var sources: [SpotlightLibrary] = []
    @State private var error: String?
    @State private var changing = false

    var body: some View {
        // A container that exists while empty, so the task below runs before
        // there is anything to show. On an empty Group it never ran.
        VStack(alignment: .trailing, spacing: MacLayout.tightSpacing) {
            ForEach(sources, id: \.id) { source in
                Toggle(isOn: Binding(get: { source.enabled }, set: { set(source.id, enabled: $0) })) {
                    if sources.count == 1 {
                        Text(PickerWords.text(.spotlightLibrary))
                    } else {
                        Text(PickerWords.text(.spotlightNamedLibrary, source.name))
                    }
                }
                .disabled(changing)
            }
            if !sources.isEmpty {
                Text(PickerWords.text(.spotlightExplanation))
                    .macTextStyle(.callout)
                    .foregroundStyle(.secondary)
            }
            if let error { Text(error).macTextStyle(.callout).foregroundStyle(.secondary) }
        }
        .task(id: library) {
            guard ReviewState.requested == nil else { return }
            await load()
        }
    }

    @MainActor
    private func load() async {
        do {
            guard case let .spotlightLibraries(libraries) = try await MacSystemActions.running().call(.spotlightLibraries)
            else { throw DaemonError.invalidFrame }
            try Task.checkCancellation()
            sources = libraries
            error = nil
        } catch let failure {
            if !Task.isCancelled { error = pickerError(failure) }
        }
    }

    @MainActor
    private func set(_ id: LibraryId, enabled: Bool) {
        changing = true
        Task {
            defer { changing = false }
            do {
                let actions = try MacSystemActions.running()
                try await actions.setSpotlight(id, enabled: enabled)
                actions.spotlight.refresh(using: actions, settingsChanged: true)
                await load()
            } catch let failure { error = pickerError(failure) }
        }
    }
}
