import AppKit
import Darwin
import Foundation
import Synchronization

/// The app owns the pane server, which stops when its standard input closes.
@MainActor
final class WordPane {
    static let shared = WordPane()

    private var binary: URL?
    private var server: EngineProcess?
    private var serverReady = false
    private var serverTask: Task<Void, Never>?

    private nonisolated static let writer = WordWriter()

    /// The receipt the picker gives for a paste held for Word: nothing was
    /// written yet, and the citation goes in as a live field after delivery.
    nonisolated static let held = UInt32.max

    func start(binary: URL) {
        self.binary = binary
        startServer()
        IntegrationPane.word.refresh()
    }

    func stop() {
        serverTask?.cancel()
        serverTask = nil
        serverReady = false
        server = nil
    }

    func perform(_ action: IntegrationAction, before: WordEffect?, engine: EngineClient) async throws -> IntegrationResult {
        switch before {
        case .stopServer: stop()
        case .restartServer: stop(); startServer()
        case .revealFiles: revealFiles()
        case nil: break
        }
        func request(_ action: IntegrationAction) async throws -> IntegrationResult {
            try await engine.requestSystemIntegration(IntegrationRequest(
                action: action, language: PickerWords.language, placementBlocked: placementBlocked,
                serverReady: serverReady && server?.peerIsOpen == true))
        }
        var result = try await request(action)
        // AppKit can see Office containers hidden from the command. Only report
        // a checked copy. Returning from Finder rechecks a manual replacement.
        if let copies = result.copies {
            let previous = placementBlocked
            inspect(copies, failed: result.problem != nil)
            if previous != placementBlocked {
                let checked = try await request(.wordStatus)
                result = IntegrationResult(button: checked.button, copies: checked.copies, docsServer: nil,
                                           problem: result.problem ?? checked.problem, status: checked.status,
                                           vaults: checked.vaults, wordServer: result.wordServer ?? checked.wordServer)
            }
        } else {
            placementBlocked = nil
            blockedAddIn = []
        }
        switch result.wordServer {
        case .start: startServer()
        case .stop: stop()
        case nil: break
        }
        return result
    }

    /// The picker passes the captured Word destination to the native helper.
    /// One that already reads the document only waits for the citation.
    nonisolated static func insert(_ citation: PickerWordCitation,
                                   destination: AccessibilityWindow.WordDestination.Binding,
                                   until deadline: ContinuousClock.Instant,
                                   authorize: @escaping @MainActor @Sendable () -> Bool = { true }) -> WordInsertion? {
        guard ContinuousClock.now < deadline, let input = try? JSONEncoder().encode(citation) else { return .refused(reason: .failed) }
        // Two helpers must never write in Word at once.
        guard !writing else { return .refused(reason: .changed) }
        guard let running = destination.reader?.take() else { return .refused(reason: .failed) }
        guard ContinuousClock.now < deadline else {
            running.process.terminate()
            return .refused(reason: .failed)
        }
        let (process, request, answer) = (running.process, running.request, running.answer)
        // At the deadline Ibis stops waiting but lets the helper finish: ended in
        // the middle, it would leave half a change and Track Changes off.
        let finished = DispatchSemaphore(value: 0)
        let said = Said()
        DispatchQueue.global(qos: .userInitiated).async {
            defer { finished.signal() }
            let allowed = DispatchQueue.main.sync {
                guard authorize(), ContinuousClock.now < deadline else { return false }
                guard writer.begin(process) else {
                    said.result = .refused(reason: .changed)
                    return false
                }
                return true
            }
            guard allowed else {
                try? request.fileHandleForWriting.close()
                return
            }
            defer { writer.finish(process) }
            let inTime = ContinuousClock.now < deadline
            if inTime { try? request.fileHandleForWriting.write(contentsOf: input) }
            try? request.fileHandleForWriting.close()
            let output = answer.fileHandleForReading.readDataToEndOfFile()
            process.waitUntilExit()
            if inTime { said.result = process.terminationReason == .exit ? insertion(output) : .unconfirmed }
        }
        let left = ContinuousClock.now.duration(to: deadline) / .seconds(1)
        guard finished.wait(timeout: .now() + max(0, left)) == .success else {
            return .unconfirmed
        }
        return said.result
    }

    nonisolated static var writing: Bool { writer.writing }

    /// Written before the semaphore says so, and read after.
    private final class Said: @unchecked Sendable {
        var result: WordInsertion?
    }

    /// What the helper answered. Without an answer Word may or may not have written it.
    nonisolated static func insertion(_ output: Data) -> WordInsertion {
        (try? JSONDecoder().decode(WordInsertion.self, from: output)) ?? .unconfirmed
    }

    private var placementBlocked: Bool?
    private var blockedAddIn: [URL] = []

    private func inspect(_ copies: WordCopies, failed: Bool) {
        let files = FileManager.default
        let wasBlocked = placementBlocked == true
        blockedAddIn = []
        placementBlocked = nil
        guard let xml = files.contents(atPath: copies.manifest),
              let word = copies.addInFiles.first, files.fileExists(atPath: word) else { return }
        let existing = files.contents(atPath: word)
        if existing == xml {
            placementBlocked = false
        } else if existing == nil || failed || wasBlocked {
            placementBlocked = true
            blockedAddIn = [URL(fileURLWithPath: copies.manifest), URL(fileURLWithPath: word)]
        }
    }

    private func revealFiles() {
        guard let source = blockedAddIn.first, let target = blockedAddIn.last else { return }
        let ready = source.deletingLastPathComponent().appendingPathComponent("For Word", isDirectory: true)
            .appendingPathComponent(target.lastPathComponent)
        do {
            try FileManager.default.createDirectory(at: ready.deletingLastPathComponent(), withIntermediateDirectories: true)
            try Data(contentsOf: source).write(to: ready, options: .atomic)
            NSWorkspace.shared.activateFileViewerSelecting([ready, target])
        } catch {
            NSWorkspace.shared.activateFileViewerSelecting(blockedAddIn)
        }
    }

    private static func message(_ errors: Data) -> String? {
        let lines = String(decoding: errors, as: UTF8.self).split(whereSeparator: \.isNewline)
        return lines.last.map { String($0.hasPrefix("ibis: ") ? $0.dropFirst(6) : $0) }
    }

    private func startServer() {
        guard let binary, serverTask == nil, server?.peerIsOpen != true,
              let child = try? EngineProcess(binary: binary, configuration: nil, arguments:
                ["word", "serve", "--with-app", "--language", PickerWords.language.rawValue]) else { return }
        server = child
        serverReady = false
        serverTask = Task { [weak self] in
            let frame = try? await child.receiveInBackground(until: .now + .milliseconds(PickerDoneMethod.deadlineMs))
            guard let self, !Task.isCancelled, self.server === child else { return }
            let status = frame.flatMap { try? JSONDecoder().decode(String.self, from: $0) }
            self.serverReady = status == "ready" && child.peerIsOpen
            if self.serverReady {
                self.serverTask = nil
                IntegrationPane.word.refresh()
            } else {
                self.server = nil
                if status == "busy" || status == nil {
                    try? await Task.sleep(for: .seconds(5))
                }
                guard !Task.isCancelled else { return }
                self.serverTask = nil
                if status == "busy" || status == nil { self.startServer() }
            }
        }
    }

    private struct Outcome: Sendable {
        let status: Int32
        let output: Data
        let errors: Data
    }

    /// A long document can keep Word busy for minutes. The picker's shortcut works again before that; the
    /// helper goes on alone, says itself when it is done, and no other one writes in Word meanwhile.
    func document(_ command: PickerActionId, change: String?, format: String?,
                  destination: AccessibilityWindow.WordDestination?, limit: Duration = .seconds(60)) async -> Bool {
        await withCheckedContinuation { reply in
            let answer = Answer(reply)
            document(command, change: change, format: format, destination: destination) { answer.give($0) }
            Task {
                try? await Task.sleep(for: limit)
                // Not a failure: the picker closes, and lets go of its own helper.
                if answer.give(true) { NoticeHUD.shared.show(SettingsDeclaration.text("picker-word-still-changing")) }
            }
        }
    }

    /// The first answer counts.
    @MainActor private final class Answer {
        private var reply: CheckedContinuation<Bool, Never>?
        init(_ reply: CheckedContinuation<Bool, Never>) { self.reply = reply }

        @discardableResult
        func give(_ ok: Bool) -> Bool {
            guard let reply else { return false }
            self.reply = nil
            reply.resume(returning: ok)
            return true
        }
    }

    /// A picker command on the front Word document, as on Windows. A bibliography in a
    /// document with no style yet, and a restyle, use the picker's format. Answers with
    /// the command's own report, or its sentence when it fails.
    private func document(_ command: PickerActionId, change: String?, format: String?, destination: AccessibilityWindow.WordDestination?,
                          finished: @escaping @MainActor (Bool) -> Void) {
        guard [.wordBibliography, .wordRefresh, .wordRestyle, .undo].contains(command),
              (command == .undo) == (change != nil),
              command != .wordRestyle || format != nil,
              let binding = destination?.active, binding.path != nil || binding.title != nil else {
            NoticeHUD.shared.show(SettingsDeclaration.text("picker-word-not-done"))
            finished(false)
            return
        }
        let process = Process()
        guard let binary, Self.writer.begin(process) else {
            NoticeHUD.shared.show(SettingsDeclaration.text("picker-word-not-done"))
            finished(false)
            return
        }
        var arguments = ["word", command == .wordBibliography ? "bibliography" : command == .undo ? "undo" : "refresh"]
        if let change { arguments += ["--change", change] }
        if let path = binding.path { arguments += ["--document", path] }
        if let title = binding.title { arguments += ["--window-title", title] }
        if command != .wordRefresh, let format { arguments += ["--style", format] }
        let restore = command == .wordRestyle && format != nil && destination?.savedPath != nil ? destination : nil
        if let path = restore?.savedPath { arguments += ["--style-window", path] }
        run(process, binary: binary, arguments: arguments, restore: restore, finished: finished) { outcome in
            if !Self.confirmed(outcome.status, outcome.output) {
                NoticeHUD.shared.show(Self.message(outcome.errors) ?? SettingsDeclaration.text("claim-word-unknown"))
                return
            }
            let said = String(decoding: outcome.output, as: UTF8.self)
                .split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }
                .filter { !$0.isEmpty }.joined(separator: " ")
            NoticeHUD.shared.show(said.isEmpty ? SettingsDeclaration.text("picker-word-done") : said)
        }
    }

    /// The helper waits on this pipe only after verifying the conversion.
    /// Closing it dismisses the offer without changing anything in Word.
    private static func offerRestore(in destination: AccessibilityWindow.WordDestination, request: FileHandle, process: Process) {
        let done = SettingsDeclaration.text("picker-word-done")
        guard destination.active != nil, process.isRunning else {
            if process.isRunning { NoticeHUD.shared.show(done) }
            try? request.close()
            return
        }
        let hud = NoticeHUD.shared
        let expires = ContinuousClock.now + .seconds(NoticeHUD.actionSeconds)
        DispatchQueue.main.asyncAfter(deadline: .now() + NoticeHUD.actionSeconds) {
            writer.dismiss(process)
        }
        hud.show(done, actionTitle: SettingsDeclaration.text("picker-word-restore-style")) {
            guard writer.restore(process) else { return }
            defer { try? request.close() }
            guard destination.active != nil, process.isRunning, ContinuousClock.now < expires,
                  (try? request.write(contentsOf: Data("R".utf8))) != nil else {
                hud.show(SettingsDeclaration.text("picker-word-not-done"))
                return
            }
        }
        writer.offer(process) { [receipt = hud.receipt] in
            try? request.close()
            hud.dismiss(receipt)
        }
    }

    // A successful command prints its report. A restore offer is
    // acknowledged separately, before the helper waits on its pipe.
    nonisolated static func confirmed(_ status: Int32, _ output: Data) -> Bool {
        status == 0 && String(data: output, encoding: .utf8)?.contains(where: { !$0.isWhitespace }) == true
    }

    /// Runs the bundled command off the main thread and answers on it.
    private func run(_ process: Process, binary: URL, arguments: [String], restore: AccessibilityWindow.WordDestination?,
                     finished: @escaping @MainActor (Bool) -> Void, answer: @escaping @MainActor (Outcome) -> Void) {
        DispatchQueue.global(qos: .userInitiated).async {
            let output = Pipe()
            let errors = Pipe()
            process.executableURL = binary
            process.arguments = arguments
            let request = restore.map { _ in Pipe() }
            if let request { process.standardInput = request }
            else { process.standardInput = FileHandle.nullDevice }
            let safe = request.map { fcntl($0.fileHandleForWriting.fileDescriptor, F_SETNOSIGPIPE, 1) == 0 } ?? true
            process.standardOutput = output
            process.standardError = errors
            var result = Outcome(status: -1, output: Data(), errors: Data())
            var offered = false
            if safe, (try? process.run()) != nil {
                // It ends by itself: each script it runs in Word has a limit. Ended
                // from here, it would leave half a change and Track Changes off.
                let reader = output.fileHandleForReading
                var written = Data()
                if let restore, let request {
                    let first = reader.readData(ofLength: 1)
                    if first == Data([0x1e]) {
                        offered = true
                        DispatchQueue.main.sync {
                            finished(true)
                            Self.offerRestore(in: restore, request: request.fileHandleForWriting, process: process)
                        }
                    } else {
                        written.append(first)
                    }
                }
                written.append(reader.readDataToEndOfFile())
                let said = errors.fileHandleForReading.readDataToEndOfFile()
                process.waitUntilExit()
                result = Outcome(status: process.terminationStatus, output: written, errors: said)
            }
            let outcome = result
            let confirmed = offered
            DispatchQueue.main.async {
                let owned = Self.writer.finish(process) || Self.writer.dismiss(process)
                // The restore marker already confirmed the initial change.
                if !confirmed { finished(Self.confirmed(outcome.status, outcome.output)) }
                guard owned, !confirmed || outcome.status != 0 || !outcome.output.isEmpty else { return }
                answer(outcome)
            }
        }
    }
}

/// Only the main actor grants writes. A worker keeps its reservation through
/// waitUntilExit, even when the picker has already stopped waiting for it.
@MainActor
final class WordWriter {
    private nonisolated let active = Mutex<Process?>(nil)
    private var pending: (process: Process, dismiss: () -> Void)?

    nonisolated init() {}

    nonisolated var writing: Bool { active.withLock { $0 != nil } }

    func begin(_ process: Process) -> Bool {
        let reserved = active.withLock { owner in
            guard owner == nil else { return false }
            owner = process
            return true
        }
        guard reserved else { return false }
        if let pending { dismiss(pending.process) }
        return true
    }

    @discardableResult
    nonisolated func finish(_ process: Process) -> Bool {
        active.withLock { owner in
            guard owner === process else { return false }
            owner = nil
            return true
        }
    }

    /// After the helper's marker it can only write again on an explicit Restore.
    func offer(_ process: Process, dismiss: @escaping () -> Void) {
        guard finish(process) else { dismiss(); return }
        pending = (process, dismiss)
    }

    func restore(_ process: Process) -> Bool {
        guard pending?.process === process else { return false }
        pending = nil
        return begin(process)
    }

    @discardableResult
    func dismiss(_ process: Process) -> Bool {
        guard let pending, pending.process === process else { return false }
        self.pending = nil
        pending.dismiss()
        return true
    }
}

/// The helper that cites in Word, started when the picker opens so that it has
/// read the document by Return. It writes only what it is sent then: without a
/// citation it ends, and Word was only read.
final class WordReader: @unchecked Sendable {
    struct Running {
        let process: Process
        let request = Pipe()
        let answer = Pipe()
    }

    private let queue = DispatchQueue(label: "com.ibiscite.word-reader", qos: .userInitiated)
    private var running: Running?
    private var ended = false
    private var reading = false
    private var offered = false
    /// macOS hasn't let Ibis control Word, so the document can't be read.
    private var refused = false

    init(running: Running? = nil) { self.running = running }

    private struct Offer: Decodable {
        let unavailable: Bool?
        let outside: Bool?
        let undo: String?
        let style: String?
        let citation: String?
    }

    /// The first line belongs to this reader. Return consumes its remaining output.
    func offer() async -> PickerDocument {
        await withCheckedContinuation { reply in
            queue.async { [self] in
                guard let running, !ended, !reading else {
                    reply.resume(returning: refused ? .needsAutomation : .unavailable)
                    return
                }
                reading = true
                let timeout = DispatchWorkItem { [weak self] in self?.stop() }
                DispatchQueue.global().asyncAfter(deadline: .now() + 15, execute: timeout)
                DispatchQueue.global(qos: .userInitiated).async { [self] in
                    let file = running.answer.fileHandleForReading
                    var data = Data()
                    // FileHandle.read(upToCount:) can wait for a full buffer on a pipe.
                    // The helper leaves stdout open while waiting for Return.
                    var buffer = [UInt8](repeating: 0, count: 8192)
                    while data.count < 4_194_304 {
                        let count = Darwin.read(file.fileDescriptor, &buffer, 8192)
                        if count < 0 && errno == EINTR { continue }
                        guard count > 0 else { break }
                        let chunk = buffer.prefix(count)
                        data.append(contentsOf: chunk)
                        if chunk.contains(10) { break }
                    }
                    timeout.cancel()
                    queue.async { [self, data] in
                        let offer = data.last == 10 ? try? JSONDecoder().decode(Offer.self, from: data) : nil
                        guard !ended, let offer, offer.unavailable != true else {
                            stop()
                            reply.resume(returning: offer?.outside == true ? .outside : .unavailable)
                            return
                        }
                        offered = true
                        reply.resume(returning: .word(citation: offer.citation, style: offer.style, undo: offer.undo))
                    }
                }
            }
        }
    }

    /// Starts only where macOS already lets Ibis control Word, so opening the
    /// picker never asks.
    func start(_ binary: URL, _ configuration: URL?, _ destination: AccessibilityWindow.WordDestination.Binding, word: pid_t) {
        queue.async { [weak self] in
            // A reading made while another helper still writes would be old at once.
            guard let self, !self.ended, self.running == nil, !WordPane.writing else { return }
            let answer = Self.permission(word)
            self.refused = Self.needsAsking(answer) || answer == OSStatus(errAEEventNotPermitted)
            guard answer == noErr else { return }
            self.running = Self.launch(binary, configuration, destination)
        }
    }

    /// Ordered before take(), with no reply on the picker side.
    func baseline() {
        queue.async { [self] in
            guard !ended, let running else { return }
            do { try running.request.fileHandleForWriting.write(contentsOf: Data("B".utf8)) }
            catch { ended = true; stop() }
        }
    }

    /// The waiting helper, once.
    func take() -> Running? {
        queue.sync {
            guard offered, !ended, let running, running.process.isRunning else { return nil }
            ended = true
            self.running = nil
            return running
        }
    }

    func stop() {
        queue.async { [self] in
            ended = true
            try? running?.request.fileHandleForWriting.close()
            if let running, running.process.isRunning { running.process.terminate() }
            running = nil
        }
    }

    deinit { if let running, running.process.isRunning { running.process.terminate() } }

    static func arguments(_ destination: AccessibilityWindow.WordDestination.Binding) -> [String] {
        ["word", "insert", "--with-app", "--offer-citation"]
            + (destination.path.map { ["--document", $0] } ?? destination.title.map { ["--window-title", $0] } ?? [])
    }

    static func launch(_ binary: URL, _ configuration: URL?, _ destination: AccessibilityWindow.WordDestination.Binding) -> Running? {
        let running = Running(process: Process())
        running.process.executableURL = binary
        running.process.arguments = arguments(destination)
        if let configuration {
            var environment = ProcessInfo.processInfo.environment
            environment["IBIS_CONFIG_DIR"] = configuration.path
            running.process.environment = environment
        }
        running.process.standardInput = running.request
        running.process.standardOutput = running.answer
        running.process.standardError = FileHandle.nullDevice
        guard fcntl(running.request.fileHandleForWriting.fileDescriptor, F_SETNOSIGPIPE, 1) == 0,
              (try? running.process.run()) != nil else { return nil }
        return running
    }

    /// Asks the person on macOS's own question, which it shows only once. False if that was answered before.
    static func ask(_ word: pid_t) async -> Bool {
        guard needsAsking(permission(word)) else { return false }
        return await withCheckedContinuation { reply in
            DispatchQueue.global(qos: .userInitiated).async {
                let target = NSAppleEventDescriptor(processIdentifier: word)
                if let word = target.aeDesc { _ = AEDeterminePermissionToAutomateTarget(word, typeWildCard, typeWildCard, true) }
                reply.resume(returning: true)
            }
        }
    }

    static func needsAsking(_ answer: OSStatus?) -> Bool { answer == OSStatus(errAEEventWouldRequireUserConsent) }

    /// What macOS says without asking anybody; nil when it took too long.
    private static func permission(_ word: pid_t) -> OSStatus? {
        // macOS can take any time to answer, and the picker opens only after this.
        let answer = Allowed()
        let finished = DispatchSemaphore(value: 0)
        DispatchQueue.global(qos: .userInitiated).async {
            let target = NSAppleEventDescriptor(processIdentifier: word)
            answer.value = target.aeDesc.map {
                AEDeterminePermissionToAutomateTarget($0, typeWildCard, typeWildCard, false)
            }
            finished.signal()
        }
        return finished.wait(timeout: .now() + 3) == .success ? answer.value : nil
    }

    /// Written before the semaphore says so, and read after.
    private final class Allowed: @unchecked Sendable {
        var value: OSStatus?
    }
}
