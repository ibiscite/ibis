import CIbisNative
import SwiftUI

/// One Settings connection to the app's daemon, independent of the picker session.
@MainActor
final class SettingsAiModel: ObservableObject {
    @Published private(set) var result: SettingsAiResult?
    @Published private(set) var busy = false
    @Published private(set) var problem: String?
    @Published private(set) var actedApp: AgentAppId?
    @Published private(set) var outcome: String?
    private let engine: EngineClient

    init(engine: EngineClient) {
        self.engine = engine.separateConnection()
    }

    var canAct: Bool { !busy && problem == nil }

    func app(_ id: AgentAppId) -> SettingsAiApp? {
        result?.apps.first { $0.app == id }
    }

    func refresh() {
        guard !busy else { return }
        busy = true
        problem = nil
        Task {
            defer { busy = false }
            await read()
        }
    }

    private func read() async {
        do {
            result = try await engine.readAiSettings()
            problem = nil
        } catch {
            problem = PickerWords.text(.aiAppsReadFailed)
        }
    }

    func change(_ operation: SettingsAiOperation, app: SettingsAiApp) {
        guard canAct else { return }
        busy = true
        actedApp = app.app
        outcome = nil
        Task {
            defer { busy = false }
            do {
                let reply = try await engine.changeAiSettings(
                    SettingsAiChangeRequest(app: app.app, operation: operation, revision: app.revision))
                result = reply
                outcome = reply.outcome
            } catch {
                // The change could have reached the client before the reply was lost.
                await read()
                outcome = PickerWords.text(.aiAppsChangeFailed)
            }
        }
    }

    var canCopy: Bool { canAct && result?.setup.isEmpty == false }

    func copySetup() {
        guard canCopy, let setup = result?.setup else { return }
        _ = withUtf8(setup) { ibis_native_copy_text($0) }
    }
}

struct SettingsAiRow: View {
    let title: String
    let app: SettingsAiApp
    let state: SettingsAiState
    @ObservedObject var model: SettingsAiModel

    private var status: AttributedString {
        var text = AttributedString(SettingsDeclaration.text(state.text))
        if let range = text.range(of: "{IBIS_VALUE}") {
            var value = AttributedString(app.value ?? "")
            switch app.state {
            case .stale, .different, .command:
                value.font = .system(.body, design: .monospaced)
            default: break
            }
            text.replaceSubrange(range, with: value)
        }
        return text
    }

    var body: some View {
        LabeledContent {
            if let action = state.action {
                Button(SettingsDeclaration.text(action.label)) { model.change(action.operation, app: app) }
                    .disabled(!model.canAct)
            }
        } label: {
            Text(title).foregroundStyle(NativeInk.labelText)
            Text(status).foregroundStyle(NativeInk.quietText)
                .fixedSize(horizontal: false, vertical: true)
                .textSelection(.enabled)
            if model.actedApp == app.app, let outcome = model.outcome {
                Text(outcome).foregroundStyle(NativeInk.quietText)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }
}
