import AppKit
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

    func apply(_ request: SettingsChangeRequest) {
        guard !busy else { return }
        busy = true
        message = nil
        Task {
            defer { busy = false }
            do {
                _ = try await engine.changeSettings(request)
                result = try await engine.readAiSettings()
            } catch {
                message = pickerError(error)
            }
        }
    }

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
    let open: (String) -> Void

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
                        Button(SettingsDeclaration.text("settings-connection-open")) { open(app.id) }
                    } label: {
                        Text(app.name).foregroundStyle(NativeInk.labelText)
                        line(app.status)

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

struct SettingsAiPermissions: View {
    @ObservedObject var model: SettingsAiModel
    let choose: (String) -> Void
    let open: () -> Void

    var body: some View {
        LabeledContent {
            Button(SettingsDeclaration.text("settings-permission-connections"), action: open)
        } label: {
            Text(SettingsDeclaration.text("ai-apps-group"))
            let state = if model.busy { "ai-apps-checking" }
                else if model.result?.apps.contains(where: \.connected) == true { "settings-permission-ai-ready" }
                else if model.result == nil { "ai-apps-read-failed" }
                else { "settings-permission-ai-needed" }
            Text(SettingsDeclaration.text(state)).foregroundStyle(NativeInk.quietText)
        }
        .onAppear { model.refresh() }
        ForEach(model.result?.apps.filter(\.connected) ?? [], id: \.id) { app in
            LabeledContent(app.name) {
                Button(SettingsDeclaration.text("settings-connection-open")) { choose(app.id) }
            }
        }
    }
}

struct SettingsAiDetail: View {
    let id: String
    @ObservedObject var model: SettingsAiModel
    let online: Bool

    var body: some View {
        if let result = model.result, let app = result.apps.first(where: { $0.id == id }) {
            Section(app.name) {
                LabeledContent {
                    if let action = app.action {
                        Button(action.label) { model.change(action.request) }.disabled(model.busy)
                    }
                    if let path = app.config {
                        Button(result.reveal) {
                            NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
                        }
                    }
                } label: { Text(app.status) }
                if let preview = app.preview {
                    Text(preview).font(.system(.caption, design: .monospaced)).textSelection(.enabled)
                }
                if let message = model.message { Text(message) }
            }
            if app.connected {
                Section {
                    Toggle(result.search, isOn: Binding(
                        get: { app.searchEnabled },
                        set: { model.apply(.setAiSearch(app: id, enabled: $0)) }
                    )).disabled(model.busy || !app.managed)
                    if !app.managed { Text(result.connectForControls).foregroundStyle(NativeInk.quietText) }
                    if let action = app.writes {
                        Toggle(result.write, isOn: Binding(
                            get: { app.writesEnabled }, set: { _ in model.change(action.request) }
                        )).disabled(model.busy)
                    }
                    LabeledContent(result.online, value: SettingsDeclaration.text(
                        online ? "settings-permission-on" : "settings-permission-off"
                    ))
                    ForEach(result.libraries, id: \.id) { library in
                        Picker(selection: Binding(
                            get: { library.grant },
                            set: { model.apply(.setAttachmentText(grant: $0, library: library.id)) }
                        )) {
                            Text(result.off).tag(SettingsAttachmentGrant.off)
                            Text(result.allowOnce).tag(SettingsAttachmentGrant.once)
                            Text(result.remember).tag(SettingsAttachmentGrant.remember)
                        } label: {
                            Text(result.attachments)
                            Text(library.name).foregroundStyle(NativeInk.quietText)
                        }.disabled(model.busy)
                    }
                }
            }
            Section(result.recent) {
                Toggle(result.queries, isOn: Binding(
                    get: { result.logQueries }, set: { model.apply(.setAiQueryLog(enabled: $0)) }
                )).disabled(model.busy)
                if !app.activity.isEmpty {
                    Button(result.clear) { model.apply(.clearAiActivity(app: id)) }.disabled(model.busy)
                }
                ForEach(Array(app.activity.enumerated()), id: \.offset) { _, event in
                    let library = result.libraries.first { $0.id == event.library }?.name ?? event.library
                    LabeledContent {
                        Text(Date(timeIntervalSince1970: TimeInterval(event.time)), format: .dateTime)
                    } label: {
                        Text(event.tool)
                        if let library { Text(library).foregroundStyle(NativeInk.quietText) }
                        if let query = event.query { Text(query).foregroundStyle(NativeInk.quietText) }
                    }
                }
            }
        }
    }
}
