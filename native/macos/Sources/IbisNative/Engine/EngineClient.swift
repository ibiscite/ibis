import CIbisNative
import Foundation

extension PreferenceValue {
    /// A choice's id, or nil for a switch.
    var choice: String? { if case let .string(id) = self { id } else { nil } }
    /// A switch's state; false for a choice.
    var isOn: Bool { if case let .boolean(on) = self { on } else { false } }
}

extension SettingsPreferences {
    /// The saved value of one row, as the engine takes it back. Read by key, so a new preference needs no Swift.
    func value(_ key: SettingsPreference) -> PreferenceValue {
        guard let data = try? JSONEncoder().encode(self),
              let values = try? JSONDecoder().decode([String: PreferenceValue].self, from: data),
              let value = values[key.rawValue] else { return .boolean(false) }
        return value
    }
}

/// Blocking file descriptors and daemon launches stay on one utility queue.
/// Reads may reconnect and replay the opening. Picker intents and clipboard
/// writes never replay.
final class EngineClient: @unchecked Sendable {
    let binary: URL
    private let configuration: URL?
    private let queue = DispatchQueue(label: "Ibis engine", qos: .userInitiated)
    private let encoder = JSONEncoder()
    private let decoder = JSONDecoder()
    private var socket: (any EngineLink)?
    private var lastOpening: PickerOpenRequest?
    private var practicing = false
    /// After reconnecting, the shell must read the recovered session before editing or delivering.
    private var restoredSession = false
    private var nextID: UInt64 = 0
    /// For Copy Diagnostics: why the last connection failed, and the latest deliveries.
    private var lastConnectionError: String?
    private var deliveries = Diagnostics.DeliveryLog()

    init(binary: URL, configuration: URL? = nil) {
        self.binary = binary
        self.configuration = configuration
    }

    /// An independent ordered stream to the same daemon, separate from the picker session.
    func separateConnection() -> EngineClient {
        EngineClient(binary: binary, configuration: configuration)
    }

    func waitForEditor(after generation: UInt64) async throws -> PickerEditorWaitResult {
        try await onQueue {
            do {
                return try self.read(PickerEditorWaitMethod.self, PickerEditorWaitRequest(after: generation),
                                     restoring: false)
            } catch {
                self.socket = nil
                throw error
            }
        }
    }

    func closeEditorWait() async {
        try? await onQueue(cancellable: false) { self.socket = nil }
    }

    func capturePolicy(_ request: PickerCapturePolicyRequest) async throws -> PasteChoice {
        try await onQueue { try self.read(PickerCapturePolicyMethod.self, request, restoring: false) }
    }

    func open(_ request: PickerOpenRequest) async throws -> PickerOpenResult {
        // A dismissal queued behind this opening must reach its request.
        try await onQueue(cancellable: request.editor == nil) {
            self.lastOpening = request
            self.practicing = false
            let opened = try self.read(PickerOpenMethod.self, request, restoring: false)
            self.restoredSession = false
            return opened
        }
    }

    /// A practice opening is safe to retry. The sample lives on that connection,
    /// so subsequent turns fail on a lost link and never recreate or replay it.
    func openPractice(_ language: Language) async throws -> PickerPracticeResult {
        try await onQueue {
            let opened = try self.read(PickerPracticeOpenMethod.self, PickerPracticeOpenRequest(language: language),
                                       restoring: false)
            self.lastOpening = nil
            self.practicing = true
            self.restoredSession = false
            return opened
        }
    }

    func practice(_ request: PickerPracticeRequest) async throws -> PickerPracticeResult {
        try await onQueue {
            guard let socket = self.socket, !self.restoredSession else { throw DaemonError.changed }
            do {
                return try self.exchange(PickerPracticeMethod.self, request, on: socket)
            } catch let error as Rejected {
                throw error
            } catch {
                self.socket = nil
                throw DaemonError.changed
            }
        }
    }

    /// End the transient connection before the next ordinary capture or opening.
    func leavePractice() async throws {
        try await onQueue {
            guard self.practicing else { return }
            self.socket = nil
            self.practicing = false
        }
    }

    /// One intent to the engine's picker session. An intent changes the
    /// citation the shell shows, so it never replays, and it is refused once
    /// a reconnect has started a new session: the shell must open again.
    func act(_ intent: PickerIntent) async throws -> PickerState {
        try await onQueue {
            if !self.restoredSession, let socket = self.socket {
                do {
                    return try self.exchange(PickerActMethod.self, intent, on: socket)
                } catch let error as Rejected {
                    throw error
                } catch {
                    self.socket = nil
                }
            }
            // A new connection holds a new, empty session. Connect now, so an
            // engine that must not be replaced says so, then open again.
            _ = try self.connect(restoring: true)
            throw DaemonError.changed
        }
    }

    /// The session as the engine holds it now, with its destination's format scope.
    func readFormat(for opening: PickerOpenRequest) async throws -> PickerState {
        try await onQueue {
            guard self.lastOpening == opening else { throw DaemonError.changed }
            return try self.read(PickerFormatMethod.self, PickerFormatRequest())
        }
    }

    /// The menu tracks on its own run loop. A hover reads the live session
    /// once and never reconnects or restores a different citation.
    func previewFormat(_ request: PickerFormatPreviewRequest, reply: @escaping @Sendable (String?) -> Void) {
        queue.async {
            guard let socket = self.socket, !self.restoredSession else { reply(nil); return }
            do {
                reply(try self.exchange(PickerFormatPreviewMethod.self, request, on: socket).text)
            } catch is Rejected {
                reply(nil)
            } catch {
                self.socket = nil
                self.lastConnectionError = Diagnostics.connectionCode(error)
                reply(nil)
            }
        }
    }

    func changeFormat(_ request: PickerChangeFormatRequest, for opening: PickerOpenRequest) async throws -> PickerState {
        try await onQueue {
            guard self.lastOpening == opening else { throw DaemonError.changed }
            do {
                return try self.exchange(PickerChangeFormatMethod.self, request, on: self.connect(restoring: true))
            } catch let error as Rejected {
                throw error
            } catch {
                self.socket = nil
                throw error
            }
        }
    }

    /// These read the revision on screen, so reconnecting to a new session cannot answer them.
    func whyFormat(_ request: PickerWhyFormatRequest) async throws -> PickerWhyFormat {
        try await readShown(PickerWhyFormatMethod.self, request)
    }

    func peek(_ request: PickerPeekRequest) async throws -> PickerPeek {
        try await readShown(PickerPeekMethod.self, request)
    }

    private func readShown<M: PickerRPC>(_ method: M.Type, _ request: M.Parameters) async throws -> M.Reply {
        try await onQueue {
            guard let socket = self.socket, !self.restoredSession else { throw DaemonError.changed }
            do {
                return try self.exchange(method, request, on: socket)
            } catch let error as Rejected {
                throw error
            } catch {
                self.socket = nil
                self.lastConnectionError = Diagnostics.connectionCode(error)
                throw error
            }
        }
    }

    func forms(_ request: PickerFormsRequest) async throws -> FormDetails {
        try await onQueue { try self.read(PickerFormsMethod.self, request) }
    }

    /// The engine's diagnostics report with this app's facts, as plain text.
    /// When no engine answers, the app's facts alone, so there is always a report.
    func diagnostics(_ facts: ShellFacts) async -> String {
        let text = try? await onQueue {
            let deliveries = self.deliveries.withVersions()
            do {
                let shell = facts.with(connectionError: self.lastConnectionError, deliveries: deliveries)
                return try self.read(DiagnosticsReportMethod.self, DiagnosticsRequest(shell: shell)).text
            } catch {
                let reason = (error as? Rejected).map { "rejected.\($0.code)" } ?? Diagnostics.connectionCode(error)
                return Diagnostics.unreachable(facts.with(connectionError: reason, deliveries: deliveries))
            }
        }
        return text ?? Diagnostics.unreachable(facts)
    }

    func readSettings(_ request: SettingsReadRequest = .read) async throws -> SettingsResult {
        try await onQueue { try self.read(SettingsReadMethod.self, request) }
    }

    func welcomeLookup(_ doi: String) async throws -> String {
        try await onQueue {
            try self.read(WelcomeLookupMethod.self, WelcomeLookupRequest(doi: doi), restoring: false).citation
        }
    }

    func settingsCatalogue(_ request: SettingsCatalogueRequest) async throws -> [SettingsCatalogueOption] {
        try await onQueue {
            try self.read(SettingsCatalogueMethod.self, request, restoring: false).options
        }
    }

    func settingsLicences(_ request: SettingsLicencesRequest) async throws -> SettingsLicencesResult {
        try await onQueue { try self.read(SettingsLicencesMethod.self, request, restoring: false) }
    }

    func backupSettings(_ file: URL, importing: Bool) async throws -> String {
        try await onQueue {
            let link = try self.connect(restoring: false)
            let request = SettingsBackupRequest(file: file.path)
            if importing {
                return try self.exchange(SettingsImportMethod.self, request, on: link).message
            }
            return try self.exchange(SettingsExportMethod.self, request, on: link).message
        }
    }

    func searchSettings(_ query: String) async throws -> [SettingsHit] {
        try await onQueue {
            try self.read(SettingsSearchMethod.self, SettingsSearchRequest(query: query), restoring: false).hits
        }
    }

    func readAiSettings() async throws -> SettingsAiResult {
        try await onQueue { try self.read(SettingsAiMethod.self, SettingsAiRequest(), restoring: false) }
    }

    func changeAiSettings(_ request: SettingsAiChangeRequest) async throws -> SettingsAiResult {
        try await onQueue {
            let link = try self.connect(restoring: false)
            do {
                return try self.exchange(SettingsAiChangeMethod.self, request, on: link)
            } catch {
                self.socket = nil
                throw error
            }
        }
    }

    func setPreference(_ key: SettingsPreference, _ value: PreferenceValue) async throws -> SettingsResult {
        try await changeSettings(.set(key: key, value: value), confirming: { $0.preferences.value(key) == value })
    }

    func setShortcut(_ binding: String?) async throws -> SettingsResult {
        try await changeSettings(.setShortcut(binding: binding), confirming: { $0.shortcut == binding })
    }

    /// A refused key comes back with `keyRefusal` and changes nothing.
    func setKey(_ command: PickerActionId, _ binding: String?) async throws -> SettingsResult {
        try await changeSettings(.setKey(binding: binding, command: command))
    }

    func setAppDelivery(_ app: String, _ choice: AppPaste?) async throws -> SettingsResult {
        try await changeSettings(.setAppDelivery(app: app, choice: choice), confirming: {
            $0.appDeliveries.first { $0.app == app }?.choice == choice
        })
    }

    func discoverZotero() async throws -> SettingsResult {
        try await readSettings(.discover)
    }

    func chooseLibrary(_ file: URL) async throws -> SettingsResult {
        try await changeSettings(.chooseFile(file: file.path), confirming: { $0.libraries.first?.file == file.path })
    }

    func chooseZotero(restoreNightly: Bool) async throws -> SettingsResult {
        try await changeSettings(restoreNightly ? .restoreNightly : .chooseZotero)
    }

    /// Writes the settings file if it is not there yet and names it, even when it cannot be read.
    func settingsFile() async throws -> SettingsFile {
        try await onQueue { try self.read(SettingsFileMethod.self, SettingsFileRequest()) }
    }

    func resetSettings() async throws -> SettingsResult { try await changeSettings(.resetAll) }
    func setEditorEndpoint(_ on: Bool) async throws -> SettingsResult {
        try await changeSettings(.setEditorEndpoint(on: on), confirming: { $0.editorEndpoint.on == on })
    }
    func undoSettingsReset(_ token: UInt64) async throws -> SettingsResult {
        try await changeSettings(.undoReset(token: token))
    }

    func changeSettings(
        _ request: SettingsChangeRequest, confirming matches: (@Sendable (SettingsResult) -> Bool)? = nil
    ) async throws -> SettingsResult {
        try await onQueue {
            let link = try self.connect(restoring: true)
            do {
                return try self.exchange(SettingsChangeMethod.self, request, on: link)
            } catch let error as Rejected {
                throw error
            } catch {
                self.socket = nil
                // The write may already be committed. A caller that knows the
                // exact saved value can confirm it with a separate read.
                if let matches, let saved = try? self.read(SettingsReadMethod.self, .read), matches(saved) {
                    return saved
                }
                throw error
            }
        }
    }

    /// A nonzero write receipt is reported to the daemon even when paste is
    /// refused. The shell holds the daemon's grant through copy and paste.
    ///
    /// A paste into Word that can be a live citation is held: `write` gets the
    /// grant first and only closes the picker (`WordPane.held`), the daemon is
    /// told it was written, and then the citation goes into the document. If
    /// the document takes no live citation, `paste` writes the text and it
    /// pastes as usual. The daemon is free by then, so the insert can ask it.
    func deliver(
        _ request: PickerDeliverRequest,
        write: @escaping @MainActor @Sendable (PickerDeliverResult) -> UInt32,
        paste: @escaping @MainActor @Sendable (PickerDeliverResult) -> UInt32 = { _ in 0 }
    ) async throws -> DeliveryReceipt? {
        try await onQueue {
            guard let socket = self.socket, !self.restoredSession else { throw DaemonError.changed }
            let app = self.lastOpening?.app
            do {
                let facts: PickerDeliveryReceiptRequest? = try socket.withDeliveryFence {
                    let grant = try self.exchange(PickerDeliverMethod.self, request, on: socket)
                    let receipt = DispatchQueue.main.sync { socket.peerIsOpen ? write(grant) : 0 }
                    let pasting = grant.plan.action == .paste
                    let held = receipt == WordPane.held
                    var result: IbisDelivery? = receipt == 0 || held ? nil
                        : (pasting ? Self.paste(receipt, on: socket) : IbisCopied)
                    do {
                        try socket.send(Data((receipt != 0 ? "true" : "false").utf8))
                    } catch {
                        // The effect already happened. Reconnect on the next read.
                        self.socket = nil
                        if grant.editor != nil { throw error }
                    }
                    if grant.editor != nil {
                        let completed = try Self.reply(Bool.self, id: self.nextID, from: socket.receive(), decoder: self.decoder)
                        guard completed else { throw DaemonError.invalidFrame }
                        self.lastOpening = nil
                        return nil
                    }
                    // A held Word citation goes in after the acknowledgement, when the
                    // engine is free for `ibis word insert` to ask it; else the text pastes.
                    if held, let citation = grant.word {
                        if WordPane.insert(citation) {
                            result = IbisPasted
                        } else {
                            let late = DispatchQueue.main.sync { paste(grant) }
                            result = late == 0 ? nil : Self.paste(late, on: socket)
                        }
                    }
                    self.deliveries.record(app: app, result: result)
                    let effect: DeliveryEffect
                    switch result {
                    case nil: effect = .writeFailed
                    case IbisPasted: effect = .pasteSent
                    case let result?:
                        effect = .copied(reason: pasting ? result.copyReason ?? .pasteUnavailable : grant.plan.reason)
                    }
                    return PickerDeliveryReceiptRequest(attemptedPaste: pasting, effect: effect,
                                                        language: self.lastOpening?.language ?? PickerWords.language,
                                                        targetLabel: grant.plan.targetLabel)
                }
                guard let facts else { return nil }
                // Only the words are retryable. The clipboard and paste
                // effects have ended, and the restart fence has been released.
                return try self.read(PickerDeliveryReceiptMethod.self, facts, restoring: false)
            } catch is Rejected {
                self.deliveries.record(app: app, result: nil)
                throw DaemonError.changed
            } catch {
                self.deliveries.record(app: app, result: nil)
                self.socket = nil
                throw error
            }
        }
    }

    typealias NativePaste = (UInt32, UnsafeMutableRawPointer?, (@convention(c) (UnsafeMutableRawPointer?) -> Bool)?) -> IbisDelivery

    /// Every paste receipt reaches native, so a paste that becomes a copy
    /// leaves an ordinary copy that clipboard managers record.
    static func paste(_ receipt: UInt32, on socket: any EngineLink, native: NativePaste = ibis_native_paste) -> IbisDelivery {
        // Without a live engine native only copies.
        guard socket.peerIsOpen else { return native(receipt, nil, nil) }
        let peer = socket as AnyObject
        return withExtendedLifetime(peer) {
            native(receipt, Unmanaged.passUnretained(peer).toOpaque()) { context in
                guard let context,
                      let active = Unmanaged<AnyObject>.fromOpaque(context).takeUnretainedValue() as? any EngineLink else {
                    return false
                }
                return active.peerIsOpen
            }
        }
    }

    private func onQueue<T>(cancellable: Bool = true, _ body: @escaping @Sendable () throws -> T) async throws -> T {
        if cancellable { try Task.checkCancellation() }
        return try await withCheckedThrowingContinuation { continuation in
            queue.async { continuation.resume(with: Result(catching: body)) }
        }
    }

    private func read<M: ReconnectableRPC>(_ method: M.Type, _ params: M.Parameters, restoring: Bool = true) throws -> M.Reply {
        do {
            return try exchange(method, params, on: connect(restoring: restoring))
        } catch let error as Rejected {
            throw error
        } catch {
            socket = nil
            lastConnectionError = Diagnostics.connectionCode(error)
            // An incompatible engine or unauthenticated peer must be fixed before retry.
            if let reason = error as? DaemonError, reason == .wrongPeer || reason == .newerEngine {
                throw reason
            }
            do {
                return try exchange(method, params, on: connect(restoring: restoring))
            } catch let error as Rejected {
                throw error
            } catch {
                socket = nil
                lastConnectionError = Diagnostics.connectionCode(error)
                throw error
            }
        }
    }

    private func connect(restoring: Bool) throws -> any EngineLink {
        if let socket { return socket }
        let connected: any EngineLink
        do {
            let endpoint = try DaemonEndpoint(binary: binary, configuration: configuration)
            connected = try DaemonSocket(endpoint)
        } catch DaemonError.noEngine {
            // No daemon could be started: an engine of the app's own serves the
            // same turns and files. Only that failure, before any daemon has
            // answered, falls back, so a newer engine or a wrong peer is never
            // bypassed; anything later is retried through the endpoint.
            connected = try PrivateEngine(binary: binary, configuration: configuration)
        }
        if restoring, let opening = lastOpening, opening.editor == nil {
            // The same opening continues, so the new engine takes back the saved citation.
            let continued = PickerOpenRequest(app: opening.app, editor: nil, file: opening.file, identity: opening.identity,
                                              language: opening.language, presentation: opening.presentation,
                                              reload: opening.reload, resume: true,
                                              site: opening.site, summoned: false)
            _ = try exchange(PickerOpenMethod.self, continued, on: connected)
            restoredSession = true
        }
        socket = connected
        return connected
    }

    private struct Request<Params: Encodable>: Encodable {
        let jsonrpc = "2.0"
        let id: UInt64
        let method: String
        let params: Params
    }

    private struct Reply<Value: Decodable>: Decodable {
        let jsonrpc: String
        let id: UInt64
        let result: Value?
        let error: Rejected?
    }

    /// A refusal: its JSON-RPC kind and the engine's error, words included.
    struct Rejected: Decodable, LocalizedError {
        let code: Int
        let data: ShellError

        var errorDescription: String? { data.text }
    }

    private func exchange<M: PickerRPC>(_ method: M.Type, _ params: M.Parameters, on socket: any EngineLink) throws -> M.Reply {
        nextID += 1
        let request = Request(id: nextID, method: method.name, params: params)
        try socket.send(encoder.encode(request))
        return try Self.reply(method, id: nextID, from: socket.receive(), decoder: decoder)
    }

    /// The reply frame to request `id`; the contract fixture tests decode through it too.
    static func reply<M: PickerRPC>(_ method: M.Type, id: UInt64, from frame: Data,
                                    decoder: JSONDecoder = JSONDecoder()) throws -> M.Reply {
        try reply(M.Reply.self, id: id, from: frame, decoder: decoder)
    }

    private static func reply<T: Decodable>(_ resultType: T.Type, id: UInt64, from frame: Data,
                                             decoder: JSONDecoder) throws -> T {
        let reply = try decoder.decode(Reply<T>.self, from: frame)
        guard reply.jsonrpc == "2.0", reply.id == id else { throw DaemonError.invalidFrame }
        if let error = reply.error { throw error }
        guard let result = reply.result else { throw DaemonError.invalidFrame }
        return result
    }
}
