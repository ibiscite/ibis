import AppKit
import CIbisNative
import Foundation
import Synchronization

extension PreferenceValue {
    /// A choice's id, or nil for a switch.
    var choice: String? { if case let .string(id) = self { id } else { nil } }
    /// A switch's state; false for a choice.
    var isOn: Bool { if case let .boolean(on) = self { on } else { false } }
}

extension SettingsPreferences {
    /// The saved value of one row, as the engine takes it back. Read by key, so a new preference needs no Swift.
    func value(_ key: SettingsPreference) -> PreferenceValue { values[key.rawValue] ?? .boolean(false) }

    /// Every saved value by key. Costs one encode, so read it once per reply.
    var values: [String: PreferenceValue] {
        guard let data = try? JSONEncoder().encode(self),
              let values = try? JSONDecoder().decode([String: PreferenceValue].self, from: data) else { return [:] }
        return values
    }
}

/// Blocking file descriptors and daemon launches stay on one utility queue.
/// Picker presses stay on the connection that produced their scenes.
final class EngineClient: @unchecked Sendable {
    let binary: URL
    private let configuration: URL?
    private let queue = DispatchQueue(label: "Ibis engine", qos: .userInitiated)
    private let encoder = JSONEncoder()
    private let decoder = JSONDecoder()
    typealias OpenSession = (URL, URL?, @escaping @Sendable (Result<Data, Error>) -> Void) throws -> any EngineSession
    private let openSession: OpenSession
    private let subscribes: Bool
    private var socket: (any EngineSession)?
    private var linkGeneration: UInt64 = 0
    /// The link that holds the open picker. Another link knows nothing of it.
    private var pickerLink: UInt64?
    /// Whether this link was asked for its changes. A link is asked once.
    private var subscribed = false
    private typealias SettingsChanges = AsyncThrowingStream<Void, Error>
    private var settingsListener: SettingsChanges.Continuation?
    private typealias Changes = AsyncThrowingStream<PickerOpenResult, Error>
    private var loading: (revision: UInt64, stream: Changes, continuation: Changes.Continuation)?
    private struct Pending<Value: Sendable>: Sendable {
        let stream: AsyncThrowingStream<Value, Error>
        let continuation: AsyncThrowingStream<Value, Error>.Continuation

        init() {
            let pending = AsyncThrowingStream<Value, Error>.makeStream(bufferingPolicy: .bufferingNewest(1))
            stream = pending.stream
            continuation = pending.continuation
        }

        func complete(_ value: Value) {
            continuation.yield(value)
            continuation.finish()
        }
    }

    private var previews: [UInt64: Pending<PreviewWireReply>] = [:]
    let pickerChanges = AsyncStream<Event>.makeStream()
    /// The checked document, each time it or a bibliography behind it was saved again.
    let savedDocuments = AsyncStream<String>.makeStream(bufferingPolicy: .bufferingNewest(1))
    /// Something else wrote the list the Library page shows.
    let savedLibraries = AsyncStream<Void>.makeStream(bufferingPolicy: .bufferingNewest(1))

    typealias HomeJobs = AsyncThrowingStream<HomeJobState, Error>
    private var home: (id: UInt64, continuation: HomeJobs.Continuation)?
    private var nextID: UInt64 = 0
    /// For Copy Diagnostics: why the last connection failed, and the latest deliveries.
    private var lastConnectionError: String?
    private var deliveries = Diagnostics.DeliveryLog()
    /// What sends the paste a granted delivery wrote: the system's, or the Demo's own document.
    private let nativePaste: NativePaste

    init(binary: URL, configuration: URL? = nil, nativePaste: @escaping NativePaste = NativeDelivery.paste,
         subscribes: Bool = true, openSession: @escaping OpenSession = NativeLink.init(binary:configuration:changed:)) {
        self.binary = binary
        self.configuration = configuration
        self.nativePaste = nativePaste
        self.openSession = openSession
        self.subscribes = subscribes
    }

    /// An independent session on the same engine.
    func separateConnection() -> EngineClient {
        EngineClient(binary: binary, configuration: configuration, nativePaste: nativePaste, subscribes: false, openSession: openSession)
    }

    /// What files dropped on Ibis are for.
    func dropped(_ files: [URL], on place: DropPlace) async throws -> DroppedFiles {
        // All of the drag or none of it: the engine counts what was dropped.
        let paths = files.allSatisfy(\.isFileURL) ? files.map(\.standardizedFileURL.path) : []
        let action = SystemAction.dropFiles(paths: paths, place: place)
        let request = SystemActionRequest(action: action, file: nil, language: PickerWords.language)
        guard case let .droppedFiles(dropped) = try await requestSystemAction(request) else { throw LinkError.invalidFrame }
        return dropped
    }

    func sendRead<M: ReconnectableRPC & SendableMetatype>(_ method: M.Type, _ request: M.Parameters) async throws -> M.Reply
        where M.Parameters: Sendable {
        try await onQueue { try self.read(M.self, request, restoring: false) }
    }

    func sendChange<M: PickerRPC & SendableMetatype>(_ method: M.Type, _ request: M.Parameters) async throws -> M.Reply
        where M.Parameters: Sendable {
        let save = Save()
        let reply = try await onQueue {
            let link = try self.connect(restoring: false)
            return try self.exchange(M.self, request, on: link)
        }
        save.end()
        return reply
    }

    @discardableResult
    func changeReference(_ request: SystemReferenceChange) async throws -> SystemReferenceChanged {
        try await requestSystemReferenceChange(request)
    }

    func startHome(_ request: HomeStartRequest) async throws -> HomeJobs {
        try await onQueue { [self] in
            let link = try self.connect(restoring: false)
            try self.subscribe(on: link)
            let job = try self.exchange(HomeStartMethod.self, request, on: link)
            // Notifications run on this same queue, including an immediate completion.
            self.endHome()
            let (stream, continuation) = HomeJobs.makeStream(bufferingPolicy: .bufferingNewest(1))
            self.home = (job.id, continuation)
            continuation.onTermination = { [weak self] reason in
                if case .cancelled = reason { self?.cancelHome(job.id) }
            }
            continuation.yield(job)
            return stream
        }
    }

    func runHome(_ request: HomeStartRequest) async throws -> HomeJobState {
        for try await job in try await startHome(request) {
            try Task.checkCancellation()
            if !job.running { return job }
        }
        try Task.checkCancellation()
        throw LinkError.changed
    }

    func cancelHome(_ id: UInt64, switched: Bool = false) {
        queue.async {
            guard self.home?.id == id, let socket = self.socket else { return }
            do {
                _ = try self.exchange(HomeCancelMethod.self, HomeJobRequest(id: id, switched: switched), on: socket)
            } catch {
                self.endHome(error)
            }
        }
    }

    private func endHome(_ error: Error = LinkError.changed) {
        home?.continuation.finish(throwing: error)
        home = nil
    }

    func closeHome() async {
        try? await onQueue(cancellable: false) {
            self.endHome()
            self.socket = nil
        }
    }

    private typealias DesktopChanges = AsyncThrowingStream<Event, Error>
    private var desktop: (stream: DesktopChanges, continuation: DesktopChanges.Continuation)?

    func desktopChanges() async throws -> AsyncThrowingStream<Event, Error> {
        try await onQueue {
            if let desktop = self.desktop { return desktop.stream }
            let link = try self.connect(restoring: false)
            try self.subscribe(on: link, desktop: true)
            let desktop = DesktopChanges.makeStream(bufferingPolicy: .bufferingOldest(16))
            self.desktop = desktop
            return desktop.stream
        }
    }

    func closeDesktop() async {
        try? await onQueue(cancellable: false) {
            self.desktop?.continuation.finish()
            self.desktop = nil
            self.socket = nil
        }
    }

    func open(_ request: PickerOpenRequest) async throws -> PickerOpenResult {
        // A dismissal queued behind this opening must reach its request.
        try await onQueue(cancellable: request.editor == nil) {
            let link = try self.connect(restoring: false)
            try self.subscribe(on: link)
            let opened = try self.exchange(LibraryOpenMethod.self, request, on: link)
            self.pickerLink = self.linkGeneration
            self.observe(opened)
            return opened
        }
    }

    func pickerInput<M: PickerRPC & SendableMetatype>(_ method: M.Type, _ request: M.Parameters) async throws
        where M.Parameters: Sendable {
        try await onQueue(cancellable: false) {
            guard let socket = self.socket, self.pickerLink == self.linkGeneration else { throw LinkError.changed }
            _ = try self.exchange(M.self, request, on: socket)
        }
    }

    func pasteCitation(_ receipt: UInt32) async -> DeliveryEffect {
        (try? await onQueue(cancellable: false) {
            guard let socket = self.socket, self.pickerLink == self.linkGeneration else { return DeliveryEffect.stopped }
            return Self.paste(receipt, on: socket, native: self.nativePaste)
        }) ?? .unknown(uncertainty: .noAnswer)
    }

    private func observe(_ opened: PickerOpenResult) {
        loading?.continuation.finish(throwing: LinkError.changed)
        loading = nil
        if opened.libraries.first?.condition == .loading {
            let (stream, continuation) = Changes.makeStream(bufferingPolicy: .bufferingNewest(1))
            loading = (opened.revision, stream, continuation)
        }
    }

    private func libraryChanged(_ opened: PickerOpenResult) {
        guard let loading, opened.revision == loading.revision else { return }
        loading.continuation.yield(opened)
        loading.continuation.finish()
    }

    func settingsChanges() async throws -> AsyncThrowingStream<Void, Error> {
        try await onQueue {
            let (stream, continuation) = SettingsChanges.makeStream(bufferingPolicy: .bufferingNewest(1))
            self.settingsListener?.finish()
            self.settingsListener = continuation
            do {
                _ = try self.connect(restoring: true)
                continuation.yield(())
                return stream
            } catch {
                continuation.finish(throwing: error)
                self.settingsListener = nil
                throw error
            }
        }
    }

    /// What stands now and every later change follow the reply, on this queue.
    private func subscribe(on link: any EngineSession, desktop: Bool? = nil) throws {
        guard !subscribed else { return }
        _ = try exchange(ChangesSubscribeMethod.self, Subscribe(desktop: desktop), on: link)
        subscribed = true
    }

    private func apply(_ change: Event) {
        switch change {
        case let .opened(opened): libraryChanged(opened)
        case let .job(job):
            guard let home, job.id == home.id else { return }
            home.continuation.yield(job)
            if !job.running {
                home.continuation.finish()
                self.home = nil
            }
        case .settings: settingsListener?.yield(())
        case let .preview(job, reply): previews[job]?.complete(reply)
        case .scene, .task: pickerChanges.continuation.yield(change)
        case let .document(path): savedDocuments.continuation.yield(path)
        case .library: savedLibraries.continuation.yield(())
        default: break
        }
    }

    private func receiveChange(_ frame: Result<Data, Error>, generation: UInt64) {
        struct Notification: Decodable { let method: String; let params: Event }
        guard generation == linkGeneration else { return }
        do {
            let notice = try decoder.decode(Notification.self, from: frame.get())
            guard notice.method == "ibis/changed" else { throw LinkError.invalidFrame }
            if let desktop {
                if case .dropped = desktop.continuation.yield(notice.params) { throw LinkError.changed }
            } else {
                apply(notice.params)
            }
        } catch {
            socket = nil
            endHome(error)
            resetChanges(error)
            settingsListener?.finish(throwing: error)
            settingsListener = nil
            desktop?.continuation.finish(throwing: error)
            desktop = nil
        }
    }

    private func resetChanges(_ error: Error) {
        loading?.continuation.finish(throwing: error)
        loading = nil
        for pending in previews.values { pending.continuation.finish(throwing: error) }
        previews.removeAll()
    }

    func libraryChange(revision: UInt64) async throws -> PickerOpenResult {
        let stream = try await onQueue {
            guard let loading = self.loading, loading.revision == revision else { throw LinkError.changed }
            return loading.stream
        }
        var changes = stream.makeAsyncIterator()
        guard let opened = try await changes.next() else { throw LinkError.changed }
        return opened
    }

    /// A menu reload has no intermediate screen to draw.
    func openWhenRead(_ request: PickerOpenRequest) async throws -> PickerOpenResult {
        let opened = try await open(request)
        guard opened.libraries.first?.condition == .loading else { return opened }
        return try await libraryChange(revision: opened.revision)
    }

    /// A practice opening is safe to retry. The sample lives on that connection,
    /// so subsequent turns fail on a lost link and never recreate or replay it.
    /// Install the waiter on the ordered queue before the reader can deliver its
    /// event. Wait outside the queue so typing and cancellation can send turns.
    func previewRequest<M: PickerRPC>(
        _ method: M.Type, _ params: M.Parameters, opening: Bool, document: PreviewDocumentHandle?
    ) async throws -> (reply: PreviewWireReply, generation: UInt64) where M.Reply == PreviewWireReply {
        // Only these two change something. Their answer can come long after the request.
        let save = [PreviewActMethod.name, PreviewLinkMethod.name].contains(method.name) ? Save() : nil
        let answer = try await previewAnswer(method, params, opening: opening, document: document)
        save?.end()
        return answer
    }

    private func previewAnswer<M: PickerRPC>(
        _: M.Type, _ params: M.Parameters, opening: Bool, document: PreviewDocumentHandle?
    ) async throws -> (reply: PreviewWireReply, generation: UInt64) where M.Reply == PreviewWireReply {
        let (reply, pending, generation) = try await onQueue {
            let reply = try self.previewExchange(M.self, params, opening: opening, document: document)
            let pending: Pending<PreviewWireReply>?
            if case .started(let job, _) = reply {
                let waiter = Pending<PreviewWireReply>()
                self.previews[job] = waiter
                pending = waiter
            } else {
                pending = nil
            }
            return (reply, pending, self.linkGeneration)
        }
        guard case .started(let job, _) = reply, let pending else { return (reply, generation) }
        if let document, let act = params as? PreviewWireActRequest,
           [.cite, .add, .citeSelection, .citeThrough, .resume].contains(act.action) {
            // Cancel the job, but still receive its answer if it already changed the picker.
            return try await withTaskCancellationHandler {
                try await Task { try await self.previewResult(pending, job: job, generation: generation) }.value
            } onCancel: {
                Task { await self.previewCleanup(PreviewCancelMethod.self, .init(job: job), document: document) }
            }
        }
        return try await previewResult(pending, job: job, generation: generation)
    }

    private func previewResult(_ pending: Pending<PreviewWireReply>, job: UInt64, generation: UInt64) async throws
        -> (PreviewWireReply, UInt64) {
        do {
            var iterator = pending.stream.makeAsyncIterator()
            guard let result = try await iterator.next() else { throw CancellationError() }
            await forgetPreview(job, generation: generation, cancel: false)
            return (result, generation)
        } catch {
            await forgetPreview(job, generation: generation, cancel: true)
            throw error
        }
    }

    private func forgetPreview(_ job: UInt64, generation: UInt64, cancel: Bool) async {
        try? await onQueue(cancellable: false) {
            guard self.linkGeneration == generation,
                  let pending = self.previews.removeValue(forKey: job) else { return }
            pending.continuation.finish()
            if cancel {
                // The engine also reclaims resources from a completion that
                // crossed the cancellation on the wire.
                _ = try self.previewExchange(PreviewCancelMethod.self, PreviewWireJobRequest(job: job), opening: false)
            }
        }
    }

    /// Closing or releasing a tile must still work from a cancelled task, but
    /// the handles belong to the link that issued them.
    func previewCleanup<M: PickerRPC>(_: M.Type, _ params: M.Parameters, document: PreviewDocumentHandle) async {
        _ = try? await onQueue(cancellable: false) {
            try self.previewExchange(M.self, params, opening: false, document: document)
        }
    }

    private func previewExchange<M: PickerRPC>(
        _ method: M.Type, _ params: M.Parameters, opening: Bool, document: PreviewDocumentHandle? = nil
    ) throws -> M.Reply {
        if let document, document.generation != linkGeneration { throw LinkError.changed }
        let socket: any EngineSession
        if let active = self.socket {
            socket = active
        } else if opening {
            socket = try self.connect(restoring: false)
        } else {
            throw LinkError.changed
        }
        try subscribe(on: socket)
        return try exchange(method, params, on: socket)
    }

    func citationFormats(matching query: String, includingKeys: Bool = false) async throws -> [SettingsCatalogueOption] {
        try await onQueue {
            let request: SettingsCatalogueRequest = includingKeys ? .appFormats(query: query) : .formats(query: query)
            return try self.read(SettingsCatalogueMethod.self, request).options
        }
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

    func searchSettings(_ query: String) async throws -> [SettingsHit] {
        try await requestSettingsSearch(.init(query: query)).hits
    }

    func changeAiSettings(_ request: SettingsAiChangeRequest) async throws -> SettingsAiResult {
        let save = Save()
        let result = try await onQueue {
            let link = try self.connect(restoring: false)
            do {
                return try self.exchange(SettingsAiChangeMethod.self, request, on: link)
            } catch {
                self.socket = nil
                throw error
            }
        }
        save.end()
        return result
    }

    func setPreference(_ key: SettingsPreference, _ value: PreferenceValue) async throws -> SettingsResult {
        try await changeSettings(.set(key: key, value: value), confirming: { $0.preferences.value(key) == value })
    }

    func setShortcut(_ binding: String?) async throws -> SettingsResult {
        try await changeSettings(.setShortcut(binding: binding), confirming: { $0.shortcut == binding })
    }

    /// A refused key comes back with `keyRefusal` and changes nothing.
    func setKey(_ row: SettingsRowId, _ binding: String?) async throws -> SettingsResult {
        try await changeSettings(.setKey(binding: binding, row: row))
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

    func changeSettings(
        _ request: SettingsChangeRequest, confirming matches: (@Sendable (SettingsResult) -> Bool)? = nil
    ) async throws -> SettingsResult {
        let save = Save()
        let result = try await onQueue {
            let link = try self.connect(restoring: true)
            do {
                return try self.exchange(SettingsChangeMethod.self, request, on: link)
            } catch let error as Rejected {
                throw error
            } catch {
                // The write may already be committed. A caller that knows the
                // exact saved value can confirm it with a separate read.
                if let matches, let saved = try? self.read(SettingsReadMethod.self, .read), matches(saved) {
                    return saved
                }
                throw error
            }
        }
        save.end()
        return result
    }

    /// Reads the Word document while the person chooses, so Return waits less.
    @MainActor func readAhead(_ destination: AccessibilityWindow.WordDestination) {
        destination.readAhead(binary, configuration)
    }

    func insertCitation(_ word: PickerWordCitation, into target: AccessibilityWindow.WordDestination) async -> (DeliveryEffect, WordInsertion?) {
        let ready = try? await onQueue(cancellable: false) { () -> AccessibilityWindow.WordDestination.Binding? in
            guard let socket = self.socket, self.pickerLink == self.linkGeneration, socket.peerIsOpen,
                  case let .inFront(destination) = Self.settled(ask: { DispatchQueue.main.sync { target.answer } })
            else { return nil }
            return destination
        }
        guard let destination = ready else { return (.stopped, nil) }
        // Word is waited for beside the queue, so nothing else in Ibis waits for a long document.
        let insertion = await withCheckedContinuation { reply in
            DispatchQueue.global(qos: .userInitiated).async {
                reply.resume(returning: WordPane.insert(word, destination: destination, until: .now + Self.wordPatience,
                                                        authorize: { target.active != nil }))
            }
        }
        switch insertion {
        case .written, .writtenWithWarning: return (.wordInserted, insertion)
        case .unconfirmed, .trackingOff: return (.unknown(uncertainty: .wordField), insertion)
        case .damaged, .refused: return (.writeFailed, insertion)
        default: return (.stopped, insertion)
        }
    }

    /// The helper ends by itself: each script it runs in Word has a limit. Its answer is the only one that says
    /// whether the citation went in, so it is waited for almost as long as the engine holds the write, 3 minutes.
    private static let wordPatience: Duration = .seconds(170)

    /// A busy Word is asked again for a few seconds. Nothing is written until it says which document it shows.
    static func settled(for limit: Duration = .seconds(5),
                        ask: () -> AccessibilityWindow.WordDestination.Answer) -> AccessibilityWindow.WordDestination.Answer {
        let end = ContinuousClock.now + limit
        while true {
            let answer = ask()
            guard case .silent = answer, ContinuousClock.now < end else { return answer }
            Thread.sleep(forTimeInterval: 0.1)
        }
    }

    typealias NativePaste = (UInt32, UnsafeMutableRawPointer?, (@convention(c) (UnsafeMutableRawPointer?) -> Bool)?) -> DeliveryEffect

    private final class PastePermission {
        let socket: any EngineLink
        let current: @Sendable () -> Bool

        init(_ socket: any EngineLink, _ current: @escaping @Sendable () -> Bool) {
            self.socket = socket
            self.current = current
        }
    }

    /// Every paste receipt reaches native, so a paste that becomes a copy
    /// leaves an ordinary copy that clipboard managers record.
    static func paste(_ receipt: UInt32, on socket: any EngineLink, native: NativePaste = NativeDelivery.paste,
                      current: @escaping @Sendable () -> Bool = { true }) -> DeliveryEffect {
        // Without a live engine native only copies.
        guard socket.peerIsOpen else { return native(receipt, nil, nil) }
        let permission = PastePermission(socket, current)
        return withExtendedLifetime(permission) {
            native(receipt, Unmanaged.passUnretained(permission).toOpaque()) { context in
                guard let context else { return false }
                let press = Unmanaged<PastePermission>.fromOpaque(context).takeUnretainedValue()
                return press.socket.peerIsOpen && press.current()
            }
        }
    }

    private func onQueue<T>(cancellable: Bool = true, _ body: @escaping @Sendable () throws -> T) async throws -> T {
        if cancellable { try Task.checkCancellation() }
        let cancelled = Mutex(false)
        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { continuation in
                queue.async {
                    if cancelled.withLock({ $0 }) { continuation.resume(throwing: CancellationError()) }
                    else { continuation.resume(with: Result(catching: body)) }
                }
            }
        } onCancel: {
            if cancellable { cancelled.withLock { $0 = true } }
        }
    }

    private func read<M: ReconnectableRPC>(_ method: M.Type, _ params: M.Parameters, restoring: Bool = true) throws -> M.Reply {
        do {
            let link = try openLink()
            do {
                return try exchange(method, params, on: attach(link, restoring: restoring))
            } catch let error as Rejected {
                throw error
            } catch {
                socket = nil
                lastConnectionError = Diagnostics.connectionCode(error)
                if error as? LinkError == .timedOut { throw error }
                return try exchange(method, params, on: connect(restoring: restoring))
            }
        } catch let error as Rejected {
            throw error
        } catch {
            socket = nil
            lastConnectionError = Diagnostics.connectionCode(error)
            throw error
        }
    }

    private func connect(restoring: Bool) throws -> any EngineSession {
        try attach(openLink(), restoring: restoring)
    }

    private func openLink() throws -> any EngineSession {
        if let socket, socket.peerIsOpen { return socket }
        socket = nil
        linkGeneration &+= 1
        let generation = linkGeneration
        endHome()
        resetChanges(LinkError.changed)
        subscribed = false
        return try openSession(binary, configuration) { [weak self] frame in
            self?.queue.async { [weak self] in self?.receiveChange(frame, generation: generation) }
        }
    }

    private func attach(_ connected: any EngineSession, restoring: Bool) throws -> any EngineSession {
        if let socket { return socket }
        // One engine serves shells in different languages, and a link speaks
        // English until told otherwise: name any other first, so every reply
        // on the link is in it.
        if PickerWords.language != .enUS {
            _ = try exchange(PickerHelloMethod.self, PickerHelloRequest(language: PickerWords.language), on: connected)
        }
        if subscribes { try subscribe(on: connected) }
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

    private func exchange<M: PickerRPC>(_ method: M.Type, _ params: M.Parameters, on socket: any EngineSession) throws -> M.Reply {
        nextID += 1
        let request = Request(id: nextID, method: method.name, params: params)
        do {
            let frame = try socket.request(encoder.encode(request))
            return try Self.reply(method, id: nextID, from: frame, decoder: decoder)
        } catch let error as Rejected {
            if error.data.code == .timedOut {
                self.socket = nil
                resetChanges(LinkError.timedOut)
                throw LinkError.timedOut
            }
            throw error
        } catch {
            self.socket = nil
            resetChanges(error)
            throw error
        }
    }

    /// The reply frame to request `id`; the contract fixture tests decode through it too.
    static func reply<M: PickerRPC>(_ method: M.Type, id: UInt64, from frame: Data,
                                    decoder: JSONDecoder = JSONDecoder()) throws -> M.Reply {
        try reply(M.Reply.self, id: id, from: frame, decoder: decoder)
    }

    private static func reply<T: Decodable>(_ resultType: T.Type, id: UInt64, from frame: Data,
                                             decoder: JSONDecoder) throws -> T {
        let reply = try decoder.decode(Reply<T>.self, from: frame)
        guard reply.jsonrpc == "2.0", reply.id == id else { throw LinkError.invalidFrame }
        if let error = reply.error { throw error }
        guard let result = reply.result else { throw LinkError.invalidFrame }
        return result
    }
}
