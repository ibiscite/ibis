import SwiftUI

struct IntegrationRow: View {
    let row: SettingsRow
    @ObservedObject var pane: IntegrationPane

    var body: some View {
        LabeledContent {
            if pane.busy {
                ProgressView().controlSize(.small)
            } else if let button = pane.result?.button {
                Button(button.label) {
                    if let page = button.open.flatMap(URL.init(string:)) { NSWorkspace.shared.open(page) }
                    pane.ask(button.action, before: button.before, progress: button.progress)
                }
            }
        } label: {
            Text(SettingsDeclaration.text(row.label)).macTextStyle(.body)
            let help = SettingsDeclaration.text(row.helpLine)
            Text(help).macTextStyle(.subheadline).foregroundStyle(supportingInk)
            if let status = pane.progress ?? pane.result?.status, !status.isEmpty, status != help {
                Text(status).macTextStyle(.callout).foregroundStyle(supportingInk)
            }
            if let problem = pane.failure ?? pane.result?.problem {
                SettingsWarning(message: problem)
            }
        }
        .help(SettingsDeclaration.text(row.help))
        .onAppear { pane.refresh() }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            pane.refresh()
        }
        ForEach(pane.result?.vaults ?? [], id: \.path) { vault in
            LabeledContent {
                HStack(spacing: DesignTokens.gapTight) {
                    if let update = vault.update {
                        Button(update.label) { pane.ask(update.action) }
                    }
                    BareSwitch(vault.name, isOn: Binding(get: { vault.installed }, set: { _ in pane.ask(vault.toggle) }))
                }
            } label: {
                Text(vault.name).macTextStyle(.body)
                Text(vault.path).macTextStyle(.subheadline).foregroundStyle(supportingInk)
                Text(vault.status).macTextStyle(.callout).foregroundStyle(supportingInk)
            }
            .disabled(pane.busy)
            .help(vault.path)
            .frame(minHeight: MacLayout.settingsRowHeight)
            .accessibilityIdentifier("ibis.obsidian.\(vault.name)")
            .anchor(.measure("obsidian-first"), if: ReviewState.requested != nil && vault == pane.result?.vaults.first)
            .anchor(.measure("obsidian-last"), if: ReviewState.requested != nil && vault == pane.result?.vaults.last)
        }
    }
}
