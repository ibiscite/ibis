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
        style = nil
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
                                   until deadline: ContinuousClock.Instant) -> WordInsertion {
        guard ContinuousClock.now < deadline, let input = try? JSONEncoder().encode(citation) else { return .refused(reason: .failed) }
        // Two helpers must never write in Word at once.
        guard beginWriting() else { return .refused(reason: .changed) }
        defer { endWriting() }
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
        guard process.terminationReason == .exit else { return .unconfirmed }
        return insertion(said.output)
    }

    /// The helper Ibis stopped waiting for, which can still be writing.
    private nonisolated static let unfinished = Mutex<Process?>(nil)
    private nonisolated static let busy = Mutex(false)
    nonisolated static var writing: Bool { busy.withLock { $0 } || unfinished.withLock { $0?.isRunning == true } }

    private nonisolated static func beginWriting() -> Bool {
        busy.withLock {
            guard !$0, unfinished.withLock({ $0?.isRunning != true }) else { return false }
            $0 = true
            return true
        }
    }

    private nonisolated static func endWriting() { busy.withLock { $0 = false } }

    /// Written before the semaphore says so, and read after.
    private final class Said: @unchecked Sendable {
        var output = Data()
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

    private struct Receipt: Decodable {
        let text: String
        let undo: Bool
        let incomplete: String
    }

    private struct UndoReply: Decodable {
        let text: String
        let retry: Bool
    }

    // Only the helper knows the time allowed for a long paper.
    private static let replyWait = Duration.seconds(86400)
    private var token: UInt64 = 0
    private var style: (helper: EngineProcess, receipt: Receipt, destination: AccessibilityWindow.WordDestination, offered: Bool)?

    private weak var styleNotice: NSViewController?

    /// Transfer the HUD's Undo once. A later picker change owns the key.
    func styleOffer(for destination: AccessibilityWindow.WordDestination?, canUndo: Bool) -> PickerIntent? {
        guard let style, !style.offered else { return nil }
        styleNotice?.view.window?.orderOut(nil)
        guard let destination, style.destination.matches(destination) else { return nil }
        guard !canUndo else {
            self.style = nil
            return nil
        }
        self.style?.offered = true
        return .wordStyle(text: style.receipt.text, token: token)
    }

    func endOffer() {
        if style?.offered == true { style = nil }
    }

    private func restyle(_ arguments: [String], over destination: AccessibilityWindow.WordDestination) async {
        defer { Self.endWriting() }
        var failure = SettingsDeclaration.text("picker-word-not-done")
        do {
            guard let binary else { throw LinkError.noEngine }
            let helper = try EngineProcess(binary: binary, configuration: nil,
                arguments: arguments + ["--with-app"] + destination.binding.arguments)
            let warning = try await helper.receiveInBackground(until: .now + Self.replyWait)
            failure = try JSONDecoder().decode(String.self, from: warning)
            try helper.send(JSONEncoder().encode("start"), until: .now + .seconds(2))
            let data = try await helper.receiveInBackground(until: .now + Self.replyWait)
            let receipt = try JSONDecoder().decode(Receipt.self, from: data)
            if receipt.undo {
                token &+= 1
                style = (helper, receipt, destination, false)
                guard destination.active != nil else { return }
                styleNotice = NoticeHUD.shared.show(receipt.text, undo: { [weak self, token] in
                    self?.undoStyle(token)
                }).contentViewController
            } else {
                NoticeHUD.shared.show(receipt.text)
            }
        } catch {
            NoticeHUD.shared.show(failure)
        }
    }

    func undoStyle(_ requested: UInt64) {
        guard requested == token, let style, Self.beginWriting() else { return }
        self.style = nil
        NoticeHUD.shared.show(SettingsDeclaration.text("document-style-restoring"), autoHide: false)
        Task {
            defer { Self.endWriting() }
            do {
                try style.helper.send(JSONEncoder().encode("undo"), until: .now + .seconds(2))
                let data = try await style.helper.receiveInBackground(until: .now + Self.replyWait)
                let reply = try JSONDecoder().decode(UndoReply.self, from: data)
                if reply.retry { self.style = (style.helper, style.receipt, style.destination, false) }
                NoticeHUD.shared.show(reply.text)
            } catch {
                NoticeHUD.shared.show(style.receipt.incomplete)
            }
        }
    }

    /// A picker command on the front Word document, as on Windows. A bibliography in a
    /// document with no style yet, and a restyle, use the picker's format. Answers with
    /// the command's own report, or its sentence when it fails.
    func document(_ command: PickerActionId, format: String?, destination: AccessibilityWindow.WordDestination?,
                  report: @escaping @MainActor (String) -> Void) {
        guard binary != nil, Self.beginWriting() else {
            report(SettingsDeclaration.text("picker-word-not-done"))
            return
        }
        style = nil
        var arguments = ["word", command == .wordBibliography ? "bibliography" : "refresh"]
        if command != .wordRefresh, let format { arguments += ["--style", format] }
        if command == .wordRestyle, format != nil {
            guard let destination else {
                Self.endWriting()
                report(SettingsDeclaration.text("picker-word-not-done"))
                return
            }
            Task { await restyle(arguments, over: destination) }
            return
        }
        run(arguments) { outcome in
            Self.endWriting()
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

    /// Runs the bundled command off the main thread and answers on it.
    private func run(_ arguments: [String], answer: @escaping @MainActor (Outcome) -> Void) {
        guard let binary else { return }
        DispatchQueue.global(qos: .userInitiated).async {
            let process = Process()
            let output = Pipe()
            let errors = Pipe()
            process.executableURL = binary
            process.arguments = arguments
            process.standardInput = FileHandle.nullDevice
            process.standardOutput = output
            process.standardError = errors
            var result = Outcome(status: -1, output: Data(), errors: Data())
            if (try? process.run()) != nil {
                // It ends by itself: each script it runs in Word has a limit. Ended
                // from here, it would leave half a change and Track Changes off.
                let written = output.fileHandleForReading.readDataToEndOfFile()
                let said = errors.fileHandleForReading.readDataToEndOfFile()
                process.waitUntilExit()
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
            + destination.arguments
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
