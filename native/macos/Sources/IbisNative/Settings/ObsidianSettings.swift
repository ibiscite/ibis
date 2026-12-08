import SwiftUI

/// Settings' Obsidian section, under the writing apps: one switch per vault.
/// It is not there at all while Obsidian lists no vaults.
struct ObsidianSettings: View {
    @ObservedObject var pane: ObsidianPane

    var body: some View {
        if pane.shows {
            Section {
                ObsidianVaultRows(pane: pane)
            } header: {
                Text(PickerWords.text(.settingsObsidian))
            } footer: {
                Text(PickerWords.text(.settingsObsidianFooter)).macTextStyle(.caption).foregroundStyle(supportingInk)
            }
        }
    }
}

/// Each vault by its folder's name, what its plugin is doing, and its switch;
/// Settings and Welcome draw the same rows.
struct ObsidianVaultRows: View {
    @ObservedObject var pane: ObsidianPane
    /// At most this many vaults, the newest first; Welcome keeps its footer in view.
    var limit = Int.max

    var body: some View {
        ForEach(pane.vaults.prefix(limit)) { vault in
            ObsidianVaultRow(vault: vault, pane: pane)
                .frame(minHeight: MacLayout.settingsRowHeight)
                // Review scrolls Settings until the first and last vaults are in view.
                .anchor(.measure("obsidian-first"), if: ReviewState.requested != nil && vault == pane.vaults.first)
                .anchor(.measure("obsidian-last"), if: ReviewState.requested != nil && vault == pane.vaults.last)
        }
    }
}

private struct ObsidianVaultRow: View {
    let vault: ObsidianVault
    @ObservedObject var pane: ObsidianPane

    /// The switch says whether the plugin is in the vault; its line says the rest.
    private var installed: Binding<Bool> {
        Binding(get: { vault.installed }, set: { pane.set(vault, on: $0) })
    }

    private var busy: Bool {
        pane.working == .vault(vault.path) || (pane.working == .all && vault.installed && !vault.current)
    }

    var body: some View {
        LabeledContent {
            HStack(spacing: MacLayout.tightSpacing) {
                if busy {
                    ProgressView().controlSize(.small)
                } else if vault.installed && !vault.current {
                    Button(PickerWords.text(.settingsObsidianUpdate), action: pane.update)
                }
                Toggle(isOn: installed) { Text(vault.name) }
                    .labelsHidden()
                    .toggleStyle(.switch)
            }
        } label: {
            Text(vault.name).macTextStyle(.body)
            Text(PickerWords.text(vault.state)).macTextStyle(.subheadline).foregroundStyle(supportingInk)
            switch pane.notes[vault.path] {
            case .reopen:
                Text(PickerWords.text(.settingsObsidianReopen)).macTextStyle(.subheadline).foregroundStyle(supportingInk)
            case let .failed(message):
                Label(message, systemImage: "exclamationmark.triangle").macTextStyle(.subheadline).foregroundStyle(.primary)
            case nil:
                EmptyView()
            }
        }
        .help(vault.path)
        .disabled(pane.working != nil)
        .accessibilityIdentifier("ibis.obsidian.\(vault.name)")
    }
}
