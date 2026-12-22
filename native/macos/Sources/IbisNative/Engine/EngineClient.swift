import AppKit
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
    func value(_ key: SettingsPreference) -> PreferenceValue { values[key.rawValue] ?? .boolean(false) }

    /// Every saved value by key. Costs one encode, so read it once per reply.
    var values: [String: PreferenceValue] {
        guard let data = try? JSONEncoder().encode(self),
              let values = try? JSONDecoder().decode([String: PreferenceValue].self, from: data) else { return [:] }
        return values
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
    private let relay: EngineRelay
    private let subscribes: Bool
    private var socket: EngineChannel?
    private var lastOpening: PickerOpenRequest?
    private var linkGeneration: UInt64 = 0
    private var changeCursor: EngineChangeCursor?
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
    private var peeks: [PickerPeekRequest: [UUID: Pending<PickerPeek>]] = [:]
    /// What the engine adds to the open picker without being asked: a suggestion or a citation.
    let pickerChanges = AsyncStream<Change>.makeStream()

    typealias HomeJobs = AsyncThrowingStream<HomeJobState, Error>
    private var home: (id: UInt64, continuation: HomeJobs.Continuation)?
    private var practicing = false
    /// After reconnecting, the shell must read the recovered session before editing or delivering.
    private var restoredSession = false
    private var nextID: UInt64 = 0
    /// For Copy Diagnostics: why the last connection failed, and the latest deliveries.
    private var lastConnectionError: String?
    private var deliveries = Diagnostics.DeliveryLog()
    /// What sends the paste a granted delivery wrote: the system's, or the Demo's own document.
    private let nativePaste: NativePaste
    private let frontApp: @MainActor @Sendable () -> String?
    private let insertWord: (@Sendable (PickerWordCitation, String?) -> WordPane.Insertion)?

    init(binary: URL, configuration: URL? = nil, nativePaste: @escaping NativePaste = ibis_native_paste,
         frontApp: @escaping @MainActor @Sendable () -> String? = { NSWorkspace.shared.frontmostApplication?.bundleIdentifier },
         insertWord: (@Sendable (PickerWordCitation, String?) -> WordPane.Insertion)? = nil,
         relay: EngineRelay? = nil) {
        self.binary = binary
        self.configuration = configuration
        self.nativePaste = nativePaste
        self.frontApp = frontApp
        self.insertWord = insertWord
        self.relay = relay ?? EngineRelay(binary: binary, configuration: configuration)
        subscribes = relay == nil
    }

    /// An independent session on this app's relay.
    func separateConnection() -> EngineClient {
        EngineClient(binary: binary, configuration: configuration, nativePaste: nativePaste, frontApp: frontApp,
                     insertWord: insertWord, relay: relay)
    }

    func systemAction(_ request: SystemActionRequest) async throws -> SystemActionResult {
        try await onQueue { try self.read(SystemActionMethod.self, request, restoring: false) }
    }

    func changeSpotlight(_ request: SpotlightChangeRequest) async throws {
        try await onQueue {
            let link = try self.connect(restoring: false)
            _ = try self.homeTurn(SystemSpotlightChangeMethod.self, request, on: link)
        }
    }

    func integration(_ request: IntegrationRequest) async throws -> IntegrationResult {
        try await onQueue {
            let link = try self.connect(restoring: false)
            return try self.homeTurn(SystemIntegrationMethod.self, request, on: link)
        }
    }

    /// Repair or Remove Ibis: the plan, or with `apply` that plan carried out.
    func maintain(_ request: MaintenanceRequest) async throws -> MaintenanceResult {
        try await onQueue {
            let link = try self.connect(restoring: false)
            return try self.homeTurn(SystemMaintenanceMethod.self, request, on: link)
        }
    }

    func sendRead<M: ReconnectableRPC>(_ method: M.Type, _ request: M.Parameters) async throws -> M.Reply
        where M.Parameters: Sendable {
        try await onQueue { try self.read(M.self, request, restoring: false) }
    }

    func sendChange<M: PickerRPC>(_ method: M.Type, _ request: M.Parameters) async throws -> M.Reply
        where M.Parameters: Sendable {
        try await onQueue {
            let link = try self.connect(restoring: false)
            return try self.homeTurn(M.self, request, on: link)
        }
    }

    func homeModel(_ language: Language) async throws -> HomeModel {
        try await onQueue {
            try self.read(HomeModelMethod.self, HomeReadRequest(language: language), restoring: false)
        }
    }

    func homeBrowse(_ language: Language, query: HomeLibraryQuery) async throws -> HomeLibraryView {
        try await onQueue {
            try self.read(HomeBrowseMethod.self, HomeBrowseRequest(language: language, query: query), restoring: false)
        }
    }

    /// The Library page's account of the library: a quick read, never a window job.
    func homeOverview(_ language: Language, libraryFile: URL?, browse: HomeSourceQuery?) async throws -> HomeLibraryOverview {
        try await onQueue {
            try self.read(HomeOverviewMethod.self,
                          HomeOverviewRequest(browse: browse, language: language, libraryFile: libraryFile?.path), restoring: false)
        }
    }

    func homeLibrary(_ request: HomeLibraryRequest) async throws -> HomeLibraryPage {
        try await onQueue {
            let link = try self.connect(restoring: false)
            return try self.homeTurn(HomeLibraryMethod.self, request, on: link)
        }
    }

    @discardableResult
    func changeReference(_ request: SystemReferenceChange) async throws -> SystemReferenceChanged {
        try await onQueue {
            let link = try self.connect(restoring: false)
            return try self.homeTurn(SystemReferenceChangeMethod.self, request, on: link)
        }
    }

    func undoProjectAppend(_ append: ProjectAppendUndo, language: Language) async throws -> ProjectUndoResult {
        try await onQueue {
            let request = ProjectUndoRequest(language: language, project: append.project, token: append.token)
            return try self.exchange(PickerProjectUndoMethod.self, request, on: self.connect(restoring: false))
        }
    }

    /// Previews, applies or undoes one change to a `.bib` file.
    func bib(_ request: BibRequest) async throws -> BibResult {
        try await onQueue {
            try self.exchange(BibRunMethod.self, request, on: self.connect(restoring: false))
        }
    }

    func startHome(_ request: HomeStartRequest) async throws -> HomeJobs {
        try await onQueue {
            let link = try self.connect(restoring: false)
            if self.changeCursor == nil { try self.subscribe(on: link) }
            let job = try self.homeTurn(HomeStartMethod.self, request, on: link)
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

    func cancelHome(_ id: UInt64) {
        queue.async {
            guard self.home?.id == id, let socket = self.socket else { return }
            do {
                _ = try self.homeTurn(HomeCancelMethod.self, HomeJobRequest(id: id), on: socket)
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

    private func homeTurn<M: PickerRPC>(_ method: M.Type, _ request: M.Parameters, on socket: EngineChannel) throws -> M.Reply {
        do {
            return try exchange(method, request, on: socket)
        } catch let error as Rejected {
            throw error
        } catch {
            self.socket = nil
            throw error
        }
    }

    private var desktop: AsyncThrowingStream<Event, Error>.Continuation?

    func desktopChanges() async throws -> AsyncThrowingStream<Event, Error> {
        try await onQueue {
            let link = try self.connect(restoring: false)
            let snapshot = try self.exchange(ChangesSubscribeMethod.self, Subscribe(desktop: true, resume: nil), on: link)
            self.changeCursor = EngineChangeCursor(snapshot)
            let (stream, continuation) = AsyncThrowingStream<Event, Error>.makeStream(bufferingPolicy: .bufferingOldest(16))
            self.desktop = continuation
            for change in snapshot.changes where self.changeCursor?.contains(change) == true {
                continuation.yield(change.event)
            }
            return stream
        }
    }

    func closeDesktop() async {
        try? await onQueue(cancellable: false) {
            self.desktop?.finish()
            self.desktop = nil
            self.socket = nil
        }
    }

    func capturePolicy(_ request: PickerCapturePolicyRequest) async throws -> PasteChoice {
        try await onQueue { try self.read(PickerCapturePolicyMethod.self, request, restoring: false) }
    }

    func open(_ request: PickerOpenRequest) async throws -> PickerOpenResult {
        // A dismissal queued behind this opening must reach its request.
        try await onQueue(cancellable: request.editor == nil) {
            self.lastOpening = request
            self.practicing = false
            let opened = try self.read(LibraryOpenMethod.self, request, restoring: false)
            self.observe(opened)
            self.restoredSession = false
            return opened
        }
    }

    private func observe(_ opened: PickerOpenResult) {
        discardPeeks()
        loading?.continuation.finish(throwing: LinkError.changed)
        loading = nil
        if opened.libraries.first?.condition == .loading {
            let (stream, continuation) = Changes.makeStream(bufferingPolicy: .bufferingNewest(1))
            loading = (opened.revision, stream, continuation)
        }
    }

    private func libraryChanged(_ opened: PickerOpenResult, revision: UInt64) {
        guard let loading, revision == loading.revision, opened.revision == revision else { return }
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

    private func subscribe(on link: EngineChannel, resume: String? = nil) throws {
        let snapshot = try exchange(ChangesSubscribeMethod.self, Subscribe(desktop: nil, resume: resume), on: link)
        let cursor = EngineChangeCursor(snapshot)
        changeCursor = cursor
        for change in snapshot.changes where cursor.contains(change) {
            apply(change)
        }
    }

    private func apply(_ change: Change) {
        switch change.event {
        case let .opened(opened): libraryChanged(opened, revision: change.revision)
        case let .job(job):
            guard let home, job.id == home.id, change.revision == job.id else { return }
            home.continuation.yield(job)
            if !job.running {
                home.continuation.finish()
                self.home = nil
            }
        case .settings, .library: settingsListener?.yield(())
        case .preview(let job, let reply) where change.session == changeCursor?.session && change.revision == job:
            previews[job]?.complete(reply)
        case .peek(let includePdf, let item, let peek) where change.session == changeCursor?.session:
            let request = PickerPeekRequest(includePdf: includePdf ? true : nil, item: item, revision: change.revision)
            if let waiters = peeks.removeValue(forKey: request) {
                for waiter in waiters.values { waiter.complete(peek) }
            }
        case .suggestion where change.session == changeCursor?.session,
             .picker where change.session == changeCursor?.session:
            pickerChanges.continuation.yield(change)
        default: break
        }
    }

    private func receiveChange(_ frame: Result<Data, Error>, generation: UInt64) {
        struct Notification<Payload: Decodable>: Decodable { let method: String; let params: Payload }
        guard generation == linkGeneration else { return }
        do {
            let frame = try frame.get()
            if let desktop, var cursor = changeCursor {
                let notice = try decoder.decode(Notification<Change>.self, from: frame)
                guard notice.method == "ibis/changed", notice.params.epoch == cursor.epoch else { throw LinkError.changed }
                if cursor.accept(notice.params) {
                    changeCursor = cursor
                    if case .resync = notice.params.event { throw LinkError.changed }
                    if case .dropped = desktop.yield(notice.params.event) { throw LinkError.changed }
                }
                return
            }
            if changeCursor != nil {
                guard let socket else { return }
                let notice = try decoder.decode(Notification<Change>.self, from: frame)
                guard notice.method == "ibis/changed", var cursor = changeCursor else { throw LinkError.invalidFrame }
                let change = notice.params
                if change.epoch != cursor.epoch {
                    try subscribe(on: socket)
                } else if cursor.accept(change) {
                    changeCursor = cursor
                    if case .resync = change.event {
                        resetChanges(LinkError.changed)
                        try subscribe(on: socket)
                    }
                    else { apply(change) }
                }
            } else {
                let notice = try decoder.decode(Notification<PickerOpenResult>.self, from: frame)
                guard notice.method == "ibis/libraryChanged" else { throw LinkError.invalidFrame }
                libraryChanged(notice.params, revision: notice.params.revision)
            }
        } catch {
            socket = nil
            endHome(error)
            resetChanges(error)
            settingsListener?.finish(throwing: error)
            settingsListener = nil
            desktop?.finish(throwing: error)
            desktop = nil
        }
    }

    private func resetChanges(_ error: Error) {
        loading?.continuation.finish(throwing: error)
        loading = nil
        for pending in previews.values { pending.continuation.finish(throwing: error) }
        previews.removeAll()
        discardPeeks(error: error)
    }

    private func discardPeeks(except revision: UInt64? = nil, error: Error = LinkError.changed) {
        for request in peeks.keys.filter({ $0.revision != revision }) {
            if let waiters = peeks.removeValue(forKey: request) {
                for pending in waiters.values { pending.continuation.finish(throwing: error) }
            }
        }
    }

    /// Await a single pushed completion outside the ordered request queue.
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
    func openPractice(_ language: Language) async throws -> PickerPracticeResult {
        try await onQueue {
            let opened = try self.read(PickerPracticeOpenMethod.self, PickerPracticeOpenRequest(language: language),
                                       restoring: false)
            self.endHome()
            self.loading?.continuation.finish(throwing: LinkError.changed)
            self.loading = nil
            self.lastOpening = nil
            self.practicing = true
            self.restoredSession = false
            return opened
        }
    }

    func practice(_ request: PickerPracticeRequest) async throws -> PickerPracticeResult {
        try await onQueue {
            guard let socket = self.socket, !self.restoredSession else { throw LinkError.changed }
            do {
                return try self.exchange(PickerPracticeMethod.self, request, on: socket)
            } catch let error as Rejected {
                throw error
            } catch {
                self.socket = nil
                if error as? LinkError == .timedOut { throw error }
                throw LinkError.changed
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
                    if error as? LinkError == .timedOut { throw error }
                }
            }
            // A new connection holds a new, empty session. Connect now, so an
            // engine that must not be replaced says so, then open again.
            _ = try self.connect(restoring: true)
            throw LinkError.changed
        }
    }

    /// The session as the engine holds it now, with its destination's format scope.
    func readFormat(for opening: PickerOpenRequest) async throws -> PickerState {
        try await onQueue {
            guard self.lastOpening == opening else { throw LinkError.changed }
            return try self.read(PickerFormatMethod.self, PickerFormatRequest())
        }
    }

    func formatMenu(_ request: PickerFormatMenuRequest) async throws -> PickerFormatMenu {
        try await readShown(PickerFormatMenuMethod.self, request)
    }

    func previewFormat(_ request: PickerFormatPreviewRequest) async throws -> PickerFormatPreviewResult {
        try await readShown(PickerFormatPreviewMethod.self, request)
    }

    func changeFormat(_ request: PickerChangeFormatRequest, for opening: PickerOpenRequest) async throws -> PickerState {
        try await onQueue {
            guard self.lastOpening == opening else { throw LinkError.changed }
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

    func renderedPeek(_ request: PickerPeekRequest) async throws -> PickerPeek {
        let token = UUID()
        let pending = try await onQueue {
            let reply = try self.exchangeShown(PickerPeekMethod.self, request)
            let pending = Pending<PickerPeek>()
            if reply.pending {
                self.peeks[request, default: [:]][token] = pending
            } else {
                pending.complete(reply)
            }
            return pending
        }
        do {
            var iterator = pending.stream.makeAsyncIterator()
            guard let reply = try await iterator.next() else { throw CancellationError() }
            try Task.checkCancellation()
            return reply
        } catch {
            try? await onQueue(cancellable: false) {
                self.peeks[request]?.removeValue(forKey: token)
                if self.peeks[request]?.isEmpty == true { self.peeks.removeValue(forKey: request) }
            }
            throw error
        }
    }

    /// Drag startup needs the offered types at once. Call only for a settled picker.
    func drag(_ request: PickerDragRequest) throws -> PickerDragResult {
        try queue.sync { try self.exchangeShown(PickerDragMethod.self, request) }
    }

    private func readShown<M: PickerRPC & SendableMetatype>(_ method: M.Type, _ request: M.Parameters) async throws -> M.Reply {
        try await onQueue { try self.exchangeShown(method, request) }
    }

    private func exchangeShown<M: PickerRPC>(_ method: M.Type, _ request: M.Parameters) throws -> M.Reply {
        guard let socket, !restoredSession else { throw LinkError.changed }
        do {
            return try exchange(method, request, on: socket)
        } catch let error as Rejected {
            throw error
        } catch {
            self.socket = nil
            lastConnectionError = Diagnostics.connectionCode(error)
            throw error
        }
    }

    /// Install the waiter on the ordered queue before the reader can deliver its
    /// event. Wait outside the queue so typing and cancellation can send turns.
    func previewRequest<M: PickerRPC>(
        _: M.Type, _ params: M.Parameters, opening: Bool, document: PreviewDocumentHandle?
    ) async throws -> (reply: PreviewWireReply, generation: UInt64) where M.Reply == PreviewWireReply {
        let (reply, pending, generation) = try await onQueue {
            let reply = try self.previewExchange(M.self, params, opening: opening, document: document)
            let pending: Pending<PreviewWireReply>?
            if case .started(let job) = reply {
                let waiter = Pending<PreviewWireReply>()
                self.previews[job] = waiter
                pending = waiter
            } else {
                pending = nil
            }
            return (reply, pending, self.linkGeneration)
        }
        guard case .started(let job) = reply, let pending else { return (reply, generation) }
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
        let socket: EngineChannel
        if let active = self.socket {
            socket = active
        } else if opening {
            socket = try self.connect(restoring: false)
        } else {
            throw LinkError.changed
        }
        if changeCursor == nil { try subscribe(on: socket) }
        return try exchange(method, params, on: socket)
    }

    func forms(_ request: PickerFormsRequest) async throws -> FormDetails {
        try await onQueue { try self.read(PickerFormsMethod.self, request) }
    }

    func citationFormats(matching query: String, includingKeys: Bool = false) async throws -> [SettingsCatalogueOption] {
        try await onQueue {
            let request: SettingsCatalogueRequest = includingKeys ? .appFormats(query: query) : .formats(query: query)
            return try self.read(SettingsCatalogueMethod.self, request).options
        }
    }

    /// The public page for a problem or an idea, filled with the version and
    /// the system; nil when no engine answers.
    func feedback(_ kind: FeedbackKind) async -> String? {
        try? await onQueue { try self.read(AppFeedbackMethod.self, FeedbackRequest(kind: kind, osVersion: nil)).url }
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

    func settingsDetail(_ request: SettingsDetailRequest) async throws -> SettingsDetailResult {
        try await onQueue {
            try self.read(SettingsDetailMethod.self, request, restoring: false)
        }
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
    func setUnpaywallEmail(_ email: String?) async throws -> SettingsResult {
        try await changeSettings(.setUnpaywallEmail(email: email), confirming: { $0.unpaywallEmail == email })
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
    /// told it can release the turn, and then the citation goes into the document.
    /// A definite refusal keeps the draft available for Copy.
    func deliver(
        _ request: PickerDeliverRequest,
        started: ContinuousClock.Instant? = Diagnostics.timingStart(),
        wordDestination: @escaping @MainActor @Sendable () -> AccessibilityWindow.WordDestination.Binding? = { nil },
        write: @escaping @MainActor @Sendable (PickerDeliverResult) -> UInt32
    ) async throws -> DeliveryReceipt? {
        try await onQueue {
            guard let socket = self.socket, !self.restoredSession else { throw LinkError.changed }
            let app = self.lastOpening?.app
            let lookup = WriteLookup(operation: request.delivery, session: self.changeCursor?.session)
            do {
                var heldUntil: ContinuousClock.Instant?
                var effectAt: ContinuousClock.Instant?
                var isWord = false
                let facts = try { () throws -> PickerDeliveryReceiptRequest? in
                    let grant = try self.exchange(PickerDeliverMethod.self, request, on: socket)
                    isWord = grant.word != nil
                    Diagnostics.timing("return-to-grant", since: started, word: isWord)
                    let receipt = DispatchQueue.main.sync { socket.peerIsOpen && ContinuousClock.now < socket.deadline ? write(grant) : 0 }
                    let pasting = grant.plan.action == .paste
                    let held = receipt == WordPane.held
                    var wordRefused = false
                    var automationDenied = false
                    var unconfirmedWord = false
                    var result: IbisDelivery? = receipt == 0 || held ? nil
                        : (pasting ? Self.paste(receipt, on: socket, native: self.nativePaste) : IbisCopied)
                    if !held { effectAt = Diagnostics.timingStart() }
                    do {
                        let ack: DeliveryAck = held ? .held : receipt == 0 ? .declined : .written
                        if held { heldUntil = .now + .milliseconds(PickerDeliveryReceiptMethod.deadlineMs) }
                        try socket.send(self.encoder.encode(ack))
                    } catch {
                        self.socket = nil
                        // A hidden picker still owes a receipt if Word never got the grant.
                        if held { return nil }
                        if grant.editor != nil { throw error }
                        // A clipboard write already happened. Report its actual effect below.
                    }
                    if grant.editor != nil {
                        let completed = try Self.reply(Bool.self, id: self.nextID, from: socket.receive(), decoder: self.decoder)
                        guard completed else { throw LinkError.invalidFrame }
                        self.lastOpening = nil
                        return nil
                    }
                    if held, let deadline = heldUntil, let citation = grant.word {
                        let insertion: WordPane.Insertion
                        if ContinuousClock.now >= deadline || !socket.peerIsOpen {
                            insertion = .refused
                        } else if let insert = self.insertWord {
                            // Demo binds the disposable document itself.
                            let front = DispatchQueue.main.sync { self.frontApp()?.lowercased() }
                            insertion = front == app?.lowercased() ? insert(citation, self.lastOpening?.file) : .refused
                        } else if let destination = DispatchQueue.main.sync(execute: wordDestination) {
                            insertion = WordPane.insert(citation, binary: self.binary, configuration: self.configuration,
                                                        destination: destination, until: deadline)
                        } else {
                            insertion = .refused
                        }
                        effectAt = Diagnostics.timingStart()
                        switch insertion {
                        case .written: result = IbisPasted
                        case .unconfirmed: unconfirmedWord = true
                        case .refused, .denied:
                            wordRefused = true
                            automationDenied = insertion == .denied
                        }
                    }
                    self.deliveries.record(app: app, result: result)
                    let effect: DeliveryEffect
                    if let sent = grant.destinationSend {
                        effect = .destinationSent(copied: receipt != 0, send: sent)
                    } else {
                        switch result {
                        case nil where unconfirmedWord: effect = .unknown(uncertainty: .wordField)
                        case nil: effect = .writeFailed
                        case IbisPasted: effect = held ? .wordInserted : .pasteSent
                        case let result?:
                            effect = .copied(reason: pasting ? result.copyReason ?? .pasteUnavailable : grant.plan.reason)
                        }
                    }
                    return PickerDeliveryReceiptRequest(attemptedPaste: pasting, delivery: request.delivery, effect: effect,
                                                        language: self.lastOpening?.language ?? PickerWords.language,
                                                        targetLabel: grant.plan.targetLabel, wordAutomationDenied: automationDenied,
                                                        wordRefused: wordRefused)
                }()
                guard let facts else {
                    guard heldUntil != nil else { return nil } // Editor completion.
                    self.deliveries.record(app: app, result: nil)
                    return DeliveryReceipt(copiedText: nil, countsForLogin: false, effect: .writeFailed, fix: nil, needsAttention: true, show: true,
                                           text: PickerWords.text(.wordInsertFailed))
                }
                // Only this connection owns the fence. Never repeat a native
                // effect when its receipt or the daemon was lost.
                do {
                    let receipt = try self.exchange(PickerDeliveryReceiptMethod.self, facts, on: socket, until: heldUntil)
                    Diagnostics.timing("effect-to-receipt", since: effectAt, word: isWord)
                    return receipt
                } catch {
                    self.socket = nil
                    // Only read the durable result. Never resend the grant or receipt.
                    let recovery = self.separateConnection()
                    if let link = try? recovery.connect(restoring: false),
                       let reply = try? recovery.exchange(WriteLookupMethod.self, lookup, on: link),
                       let receipt = reply.receipt {
                        return receipt
                    }
                    let word: PickerWord
                    switch (facts.wordRefused == true, facts.effect) {
                    case (_, .copied(.clipboardChanged)): word = .deliveryClipboardChanged
                    case (_, .copied(.priorPaste)): word = .deliveryPriorPaste
                    case (_, .unknown(.wordField)): word = .wordFieldUnconfirmed
                    case (_, .wordInserted): word = .wordInserted
                    case (_, .destinationSent(false, .confirmed)): word = .deliverySentCopyFailed
                    case (_, .destinationSent(_, .confirmed)): word = .deliveryAppConfirmedGeneric
                    case (_, .destinationSent(false, .unconfirmed)): word = .deliveryAppUnconfirmedCopyFailed
                    case (_, .destinationSent(_, .unconfirmed)): word = .deliveryAppUnconfirmedGeneric
                    case (_, .pasteSent): word = .deliveryPasteSent
                    case (_, .copied): word = .copied
                    case (true, .writeFailed): word = .wordInsertFailed
                    case (_, .unknown): word = .deliveryPartialInput
                    case (false, .writeFailed): throw error
                    }
                    return DeliveryReceipt(copiedText: nil, countsForLogin: false, effect: facts.effect, fix: nil, needsAttention: true, show: true,
                                           text: PickerWords.text(word))
                }
            } catch let error as Rejected {
                self.deliveries.record(app: app, result: nil)
                if error.data.code == .alreadyDelivered || error.data.code == .timedOut { throw error }
                throw LinkError.changed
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

    private func connect(restoring: Bool) throws -> EngineChannel {
        try attach(openLink(), restoring: restoring)
    }

    private func openLink() throws -> EngineChannel {
        if let socket, socket.peerIsOpen { return socket }
        socket = nil
        linkGeneration &+= 1
        let generation = linkGeneration
        endHome()
        resetChanges(LinkError.changed)
        if !subscribes { changeCursor = nil }
        return try relay.channel(queue: queue) { [weak self] frame in
            self?.receiveChange(frame, generation: generation)
        }
    }

    private func attach(_ connected: EngineChannel, restoring: Bool) throws -> EngineChannel {
        if let socket { return socket }
        // One engine serves shells in different languages, and a link speaks
        // English until told otherwise: name any other first, so every reply
        // on the link is in it.
        if PickerWords.language != .enUS {
            _ = try exchange(PickerHelloMethod.self, PickerHelloRequest(language: PickerWords.language), on: connected)
        }
        if subscribes {
            do {
                try subscribe(on: connected, resume: changeCursor?.session)
            } catch let error as Rejected where error.data.code == .badInput && changeCursor?.session != nil {
                try subscribe(on: connected)
            }
        }
        if restoring, let opening = lastOpening, opening.editor == nil {
            // The same opening continues, so the new engine takes back the saved citation.
            let continued = PickerOpenRequest(app: opening.app, appRun: opening.appRun, editor: nil, file: opening.file,
                                              historyDocument: opening.historyDocument, identity: opening.identity,
                                              language: opening.language, presentation: opening.presentation,
                                              reload: opening.reload, resume: true,
                                              rowsFirst: opening.rowsFirst, site: opening.site, summoned: false)
            observe(try exchange(LibraryOpenMethod.self, continued, on: connected))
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

    private func exchange<M: PickerRPC>(_ method: M.Type, _ params: M.Parameters, on socket: EngineChannel,
                                       until deadline: ContinuousClock.Instant? = nil) throws -> M.Reply {
        socket.deadline = deadline ?? .now + .milliseconds(method.deadlineMs)
        nextID += 1
        let request = Request(id: nextID, method: method.name, params: params)
        do {
            try socket.expect(id: nextID)
            try socket.send(encoder.encode(request))
            let reply = try Self.reply(method, id: nextID, from: socket.receive(), decoder: decoder)
            if let state = reply as? PickerState { discardPeeks(except: state.revision) }
            return reply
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
