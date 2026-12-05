import CIbisNative
import SwiftUI

@MainActor
final class SettingsAiModel: ObservableObject {
    @Published private(set) var result: SettingsAiResult?
    @Published private(set) var busy = false
    @Published private(set) var message: String?
    @Published private(set) var copyNotice: String?
    private let engine: EngineClient

    init(engine: EngineClient) { self.engine = engine }

    func refresh() { send() }

    func change(_ request: SettingsAiChangeRequest) { send(request) }

    private func send(_ request: SettingsAiChangeRequest? = nil) {
        guard !busy else { return }
        busy = true
        message = nil
        copyNotice = nil
        Task {
            defer { busy = false }
            do {
                let reply = if let request {
                    try await engine.changeAiSettings(request)
                } else {
                    try await engine.readAiSettings()
                }
                result = reply
                message = reply.outcome
            } catch {
                // A lost reply might follow a completed change. Read once more.
                result = nil
                if request != nil { result = try? await engine.readAiSettings() }
                message = (error as? EngineClient.Rejected)?.data.text
                    ?? SettingsDeclaration.text(request == nil ? "ai-apps-read-failed" : "ai-apps-change-failed")
            }
        }
    }

    func copySetup() {
        guard !busy, let setup = result?.setup else { return }
        let copied = withUtf8(setup) { ibis_native_copy_text($0) }
        copyNotice = SettingsDeclaration.text(copied ? "ai-apps-copied" : "ai-apps-copy-failed")
    }
}

struct SettingsAiPane: View {
    let title: String
    let helpLine: String
    @ObservedObject var model: SettingsAiModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            LabeledContent {
                Button(SettingsDeclaration.text("ai-apps-refresh")) { model.refresh() }
                    .disabled(model.busy)
            } label: {
                Text(title).foregroundStyle(NativeInk.labelText)
                line(helpLine)
            }
            if let message = model.message { line(message) }
            if let result = model.result {
                if result.apps.isEmpty { line(SettingsDeclaration.text("ai-apps-empty")) }
                ForEach(result.apps, id: \.id) { app in
                    Divider()
                    LabeledContent {
                        if let action = app.action {
                            Button(action.label) { model.change(action.request) }
                                .accessibilityLabel(Text("\(action.label) · \(app.name)"))
                                .disabled(model.busy)
                        }
                    } label: {
                        Text(app.name).foregroundStyle(NativeInk.labelText)
                        line(app.status)
                        if let preview = app.preview {
                            line(preview)
                                .font(.system(.caption, design: .monospaced))
                                .textSelection(.enabled)
                        }
                    }
                }
                Divider()
                LabeledContent {
                    Button(SettingsDeclaration.text("ai-apps-copy")) { model.copySetup() }
                        .disabled(model.busy || result.setup == nil)
                } label: {
                    Text(SettingsDeclaration.text("ai-apps-manual-setup")).foregroundStyle(NativeInk.labelText)
                    line(SettingsDeclaration.text(result.setup == nil ? "ai-apps-setup-unavailable" : "ai-apps-setup-description"))
                    if let notice = model.copyNotice { line(notice) }
                }
            } else if model.busy {
                line(SettingsDeclaration.text("ai-apps-checking"))
            }
        }
        .onAppear { model.refresh() }
    }

    private func line(_ text: String) -> some View {
        Text(text)
            .foregroundStyle(NativeInk.quietText)
            .fixedSize(horizontal: false, vertical: true)
    }
}
