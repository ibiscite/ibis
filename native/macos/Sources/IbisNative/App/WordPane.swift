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
                result = IntegrationResult(button: checked.button, copies: checked.copies,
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
    nonisolated static func insert(_ citation: PickerWordCitation, binary: URL, configuration: URL?,
                                   destination: AccessibilityWindow.WordDestination.Binding,
                                   until deadline: ContinuousClock.Instant,
                                   authorize: @escaping @MainActor @Sendable () -> Bool = { true }) -> WordInsertion? {
        guard ContinuousClock.now < deadline, let input = try? JSONEncoder().encode(citation) else { return .refused(reason: .failed) }
        // Two helpers must never write in Word at once.
        guard !writing else { return .refused(reason: .changed) }
        guard let running = destination.reader?.take() ?? WordReader.launch(binary, configuration, destination)
        else { return .refused(reason: .failed) }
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
            guard DispatchQueue.main.sync(execute: authorize), ContinuousClock.now < deadline else {
                try? request.fileHandleForWriting.close()
                finished.signal()
                return
            }
            try? request.fileHandleForWriting.write(contentsOf: input)
            try? request.fileHandleForWriting.close()
            said.output = answer.fileHandleForReading.readDataToEndOfFile()
            process.waitUntilExit()
            finished.signal()
        }
        let left = ContinuousClock.now.duration(to: deadline) / .seconds(1)
        guard finished.wait(timeout: .now() + max(0, left)) == .success else {
            unfinished.withLock { $0 = process }
            return .unconfirmed
        }
        guard let output = said.output else { return nil }
        guard process.terminationReason == .exit else { return .unconfirmed }
        return insertion(output)
    }

    /// The helper Ibis stopped waiting for, which can still be writing.
    private nonisolated static let unfinished = Mutex<Process?>(nil)
    nonisolated static var writing: Bool { unfinished.withLock { $0?.isRunning == true } }

    /// Written before the semaphore says so, and read after.
    private final class Said: @unchecked Sendable {
        var output: Data?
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
            let frame = try? await child.receiveInBackground(until: .now + .milliseconds(PickerDeliveryReceiptMethod.deadlineMs))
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

    /// A picker command on the front Word document, as on Windows. A bibliography in a
    /// document with no style yet, and a restyle, use the picker's format. Answers with
    /// the command's own report, or its sentence when it fails.
    func document(_ command: PickerActionId, format: String?, destination: AccessibilityWindow.WordDestination?,
                  report: @escaping @MainActor (String) -> Void) {
        guard !Self.writing else {
            report(SettingsDeclaration.text("picker-word-not-done"))
            return
        }
        var arguments = ["word", command == .wordBibliography ? "bibliography" : "refresh"]
        if command != .wordRefresh, let format { arguments += ["--style", format] }
        let restore = command == .wordRestyle && format != nil && destination?.savedPath != nil ? destination : nil
        if let path = restore?.savedPath { arguments += ["--style-window", path] }
        run(arguments, restore: restore) { outcome in
            if outcome.status != 0 {
                report(Self.message(outcome.errors) ?? SettingsDeclaration.text("picker-word-not-done"))
                return
            }
            let said = String(decoding: outcome.output, as: UTF8.self)
                .split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }
                .filter { !$0.isEmpty }.joined(separator: " ")
            report(said.isEmpty ? SettingsDeclaration.text("picker-word-done") : said)
        }
    }

    /// The helper waits on this pipe only after verifying the conversion.
    /// Closing it dismisses the offer without changing anything in Word.
    private static func offerRestore(in destination: AccessibilityWindow.WordDestination, request: FileHandle, process: Process) {
        let done = SettingsDeclaration.text("picker-word-done")
        guard process.isRunning, destination.active != nil, !writing else {
            try? request.close()
            NoticeHUD.shared.show(done)
            return
        }
        let expires = ContinuousClock.now + .seconds(7)
        var pending = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 7) {
            guard pending else { return }
            pending = false
            try? request.close()
        }
        NoticeHUD.shared.show(done, actionTitle: SettingsDeclaration.text("picker-word-restore-style")) {
            guard pending else { return }
            pending = false
            defer { try? request.close() }
            guard process.isRunning, destination.active != nil, !writing, ContinuousClock.now < expires,
                  (try? request.write(contentsOf: Data("R".utf8))) != nil else {
                NoticeHUD.shared.show(SettingsDeclaration.text("picker-word-not-done"))
                return
            }
            unfinished.withLock { $0 = process }
        }
    }

    /// Runs the bundled command off the main thread and answers on it.
    private func run(_ arguments: [String], restore: AccessibilityWindow.WordDestination?,
                     answer: @escaping @MainActor (Outcome) -> Void) {
        guard let binary else { return }
        DispatchQueue.global(qos: .userInitiated).async {
            let process = Process()
            let output = Pipe()
            let errors = Pipe()
            process.executableURL = binary
            process.arguments = arguments
            let request = restore.map { _ in Pipe() }
            if let request {
                process.standardInput = request
                if fcntl(request.fileHandleForWriting.fileDescriptor, F_SETNOSIGPIPE, 1) != 0 {
                    try? request.fileHandleForWriting.close()
                }
            } else {
                process.standardInput = FileHandle.nullDevice
            }
            process.standardOutput = output
            process.standardError = errors
            var result = Outcome(status: -1, output: Data(), errors: Data())
            if (try? process.run()) != nil {
                // It ends by itself: each script it runs in Word has a limit. Ended
                // from here, it would leave half a change and Track Changes off.
                let reader = output.fileHandleForReading
                var written = Data()
                var offered = false
                if let restore, let request {
                    let first = reader.readData(ofLength: 1)
                    if first == Data([0x1e]) {
                        offered = true
                        Task { @MainActor in
                            Self.offerRestore(in: restore, request: request.fileHandleForWriting, process: process)
                        }
                    } else {
                        written.append(first)
                    }
                }
                written.append(reader.readDataToEndOfFile())
                let said = errors.fileHandleForReading.readDataToEndOfFile()
                process.waitUntilExit()
                if offered && process.terminationStatus == 0 && written.isEmpty { return }
                result = Outcome(status: process.terminationStatus, output: written, errors: said)
            }
            let finished = result
            Task { @MainActor in answer(finished) }
        }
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

    /// Starts only where macOS already lets Ibis control Word, so opening the
    /// picker never asks.
    func start(_ binary: URL, _ configuration: URL?, _ destination: AccessibilityWindow.WordDestination.Binding, word: pid_t) {
        queue.async { [weak self] in
            // A reading made while another helper still writes would be old at once.
            guard let self, !self.ended, self.running == nil, !WordPane.writing, Self.mayControl(word) else { return }
            self.running = Self.launch(binary, configuration, destination)
        }
    }

    /// The waiting helper, once.
    func take() -> Running? {
        queue.sync {
            ended = true
            defer { running = nil }
            return running?.process.isRunning == true ? running : nil
        }
    }

    func stop() {
        queue.async { [self] in
            ended = true
            running?.process.terminate()
            running = nil
        }
    }

    deinit { running?.process.terminate() }

    static func launch(_ binary: URL, _ configuration: URL?, _ destination: AccessibilityWindow.WordDestination.Binding) -> Running? {
        let running = Running(process: Process())
        running.process.executableURL = binary
        running.process.arguments = ["word", "insert", "--with-app"]
            + (destination.path.map { ["--document", $0] } ?? [])
            + (destination.title.map { ["--window-title", $0] } ?? [])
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

    private static func mayControl(_ word: pid_t) -> Bool {
        let target = NSAppleEventDescriptor(processIdentifier: word)
        guard let address = target.aeDesc else { return false }
        return AEDeterminePermissionToAutomateTarget(address, typeWildCard, typeWildCard, false) == noErr
    }
}
