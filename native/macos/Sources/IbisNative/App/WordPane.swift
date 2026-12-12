import AppKit
import Darwin
import Foundation
import OSLog

/// The Ibis pane in Word: Settings sets it up with the bundled `ibis word setup`,
/// and the app runs `ibis word serve` for as long as it runs, so nobody needs a
/// terminal. The server stops when its standard input closes, so it ends with the
/// app even after a crash.
@MainActor
final class WordPane: ObservableObject {
    static let shared = WordPane()

    /// The Settings row's state id: working, removing, or the one `ibis word status` names.
    @Published private(set) var state = "needed"
    private var binary: URL?
    private var server: EngineProcess?

    /// The receipt the picker gives for a paste held for Word: nothing was
    /// written yet, and the citation goes in as a live field after delivery.
    nonisolated static let held = UInt32.max

    func start(binary: URL) {
        self.binary = binary
        startServer()
        refresh()
    }

    func stop() {
        server = nil
    }

    func refresh() {
        guard !busy else { return }
        run(["word", "status", "--json"]) { [weak self] result in
            guard let self, !self.busy else { return }
            // An older add-in: macOS keeps the command out of Word's container, so the app
            // places the fresh manifest itself, then reads the state again.
            if !self.placedAddIn {
                self.placedAddIn = true
                switch Self.placeNewerAddIn(from: result.output) {
                case .placed:
                    self.refresh()
                    return
                case let .blocked(files):
                    self.blockedAddIn = files
                case .current:
                    self.blockedAddIn = []
                }
            }
            var state = Self.state(from: result.output)
            if !self.blockedAddIn.isEmpty, state == "ready" || state == "outdated" { state = "refresh-blocked" }
            // A server of the app's own that is still starting is not stopped.
            if state == "stopped" {
                if self.server?.peerIsOpen == true { state = "ready" } else { self.startServer() }
            }
            self.state = state
        }
    }

    /// macOS asks for the account's password or Touch ID before it trusts the certificate.
    /// Also renews the certificate, updates the add-in and restarts the server.
    func setUp() {
        stop()
        perform(["word", "setup"], as: "working") { [weak self] in self?.startServer() }
    }

    func remove() {
        perform(["word", "remove"], as: "removing") { [weak self] in self?.stop() }
    }

    private var busy: Bool { state == "working" || state == "removing" }

    private func perform(_ arguments: [String], as phase: String, then done: @escaping () -> Void) {
        guard !busy else { return }
        state = phase
        run(arguments) { [weak self] result in
            guard let self else { return }
            self.state = "needed"
            if result.status == 0 {
                done()
            } else {
                Self.explain(result.errors)
            }
            self.refresh()
        }
    }

    /// `denied`: macOS has not let Ibis control Word.
    enum Insertion { case written, refused, unconfirmed, denied }

    /// Puts the Demo's citation into its disposable Word document as a live field.
    /// The first time, macOS asks whether Ibis may control Word, so the wait is long.
    nonisolated static func insertDemo(_ citation: PickerWordCitation, libraryFile: String?, binary: URL,
                                      profile: URL, document: URL) -> Insertion {
        guard let input = try? JSONEncoder().encode(citation) else { return .refused }
        let process = Process()
        let request = Pipe()
        let answer = Pipe()
        process.executableURL = binary
        process.arguments = (libraryFile.map { ["--file", $0] } ?? [])
            + ["word", "insert", "--with-app", "--demo-document", document.path]
        var environment = ProcessInfo.processInfo.environment
        environment["IBIS_CONFIG_DIR"] = profile.path
        process.environment = environment
        process.standardInput = request
        process.standardOutput = answer
        process.standardError = FileHandle.nullDevice
        guard (try? process.run()) != nil else { return .refused }
        let deadline = Self.stopAfterBudget(process, milliseconds: PickerDeliveryReceiptMethod.deadlineMs)
        try? request.fileHandleForWriting.write(contentsOf: input)
        try? request.fileHandleForWriting.close()
        let output = answer.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        deadline.cancel()
        guard process.terminationReason == .exit else { return .unconfirmed }
        let outcome = try? JSONSerialization.jsonObject(with: output) as? [String: Any]
        if outcome?["outcome"] as? String == "unconfirmed" { return .unconfirmed }
        if outcome?["outcome"] as? String == "automation" { return .denied }
        if outcome?["outcome"] as? String == "refused" { return .refused }
        guard process.terminationStatus == 0 else { return .unconfirmed }
        return outcome?["outcome"] as? String == "written" ? .written : .unconfirmed
    }

    /// Set once a refresh tried to place the add-in, so a copy macOS refuses is not retried in a loop.
    private var placedAddIn = false
    /// The new manifest, then each older copy macOS kept the app from replacing.
    private(set) var blockedAddIn: [URL] = []

    private enum Placement { case current, placed, blocked([URL]) }
    private static let log = Logger(subsystem: "org.ibiscite.ibis", category: "word")

    /// Copies the manifest `ibis word status` names over each copy of the add-in that Word,
    /// PowerPoint or Excel keeps, where one is there and differs. The app compares them itself:
    /// macOS can keep the command from reading those apps' containers.
    private static func placeNewerAddIn(from output: Data) -> Placement {
        guard let status = try? JSONSerialization.jsonObject(with: output) as? [String: Any],
              let manifest = status["manifest"] as? String,
              let targets = status["add_in_files"] as? [String] else {
            log.notice("Word add-in: status named no copies to check")
            return .current
        }
        guard let xml = FileManager.default.contents(atPath: manifest) else {
            log.error("Word add-in: could not read the new manifest")
            return .current
        }
        var placed = false
        var blocked: [URL] = []
        for target in targets {
            let url = URL(fileURLWithPath: target)
            guard FileManager.default.fileExists(atPath: target) else {
                log.info("Word add-in: no copy at \(target, privacy: .public)")
                continue
            }
            // An unreadable copy counts as older: it is replaced rather than trusted.
            let existing = FileManager.default.contents(atPath: target)
            if existing == xml {
                log.info("Word add-in: current at \(target, privacy: .public)")
                continue
            }
            log.notice("Word add-in: \(existing == nil ? "unreadable" : "older", privacy: .public) at \(target, privacy: .public)")
            do {
                try xml.write(to: url, options: .atomic)
                placed = true
                log.notice("Word add-in: replaced \(target, privacy: .public)")
            } catch {
                // A temporary file beside it can be refused where the file itself is not.
                do {
                    let handle = try FileHandle(forWritingTo: url)
                    try handle.truncate(atOffset: 0)
                    try handle.write(contentsOf: xml)
                    try handle.close()
                    placed = true
                    log.notice("Word add-in: overwrote \(target, privacy: .public)")
                } catch let second {
                    blocked.append(url)
                    log.error("Word add-in: could not replace \(target, privacy: .public): \(error.localizedDescription, privacy: .public); \(second.localizedDescription, privacy: .public)")
                }
            }
        }
        if !blocked.isEmpty {
            // macOS lets Finder do what it refuses Ibis: a copy already named for Word, to drag
            // onto the old one. Its own folder keeps it apart from the manifest Ibis serves.
            let ready = URL(fileURLWithPath: manifest).deletingLastPathComponent()
                .appendingPathComponent("For Word", isDirectory: true).appendingPathComponent("ibis-word.xml")
            do {
                try FileManager.default.createDirectory(at: ready.deletingLastPathComponent(),
                                                        withIntermediateDirectories: true)
                try xml.write(to: ready, options: .atomic)
            } catch {
                log.error("Word add-in: could not make the copy for Finder: \(error.localizedDescription, privacy: .public)")
                return .blocked([URL(fileURLWithPath: manifest)] + blocked)
            }
            return .blocked([ready] + blocked)
        }
        return placed ? .placed : .current
    }

    /// Shows the new add-in file, already named for Word, and each older copy in Finder, for the
    /// person to drag over: macOS lets Finder replace it where it refuses Ibis.
    func revealBlockedAddIn() {
        NSWorkspace.shared.activateFileViewerSelecting(blockedAddIn)
    }

    private static func state(from output: Data) -> String {
        let status = try? JSONSerialization.jsonObject(with: output) as? [String: Any]
        return status?["state"] as? String ?? "needed"
    }

    /// The command's own sentence, without the program's name in front.
    private static func explain(_ errors: Data) {
        guard let text = message(errors) else { return }
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = text
        alert.runModal()
    }

    private static func message(_ errors: Data) -> String? {
        let lines = String(decoding: errors, as: UTF8.self).split(whereSeparator: \.isNewline)
        return lines.last.map { String($0.hasPrefix("ibis: ") ? $0.dropFirst(6) : $0) }
    }

    private func startServer() {
        guard let binary, server?.peerIsOpen != true else { return }
        server = try? EngineProcess(binary: binary, configuration: nil, arguments:
            ["word", "serve", "--with-app", "--language", PickerWords.language.rawValue])
    }

    /// Called on the picker's ordered engine queue. The pane asks again just
    /// before its single Word write, after it has finished formatting.
    nonisolated static func insert(_ citation: PickerWordCitation, until deadline: ContinuousClock.Instant, inFront: () -> Bool) -> Insertion {
        guard let server = DispatchQueue.main.sync(execute: { shared.server }), server.peerIsOpen else {
            return .refused
        }
        server.deadline = deadline
        return insert(citation, over: server, inFront: inFront) {
            // A broken stream cannot carry a later citation's reply.
            DispatchQueue.main.sync {
                if shared.server === server { shared.stop() }
            }
        }
    }

    nonisolated static func insert(_ citation: PickerWordCitation, over server: any EngineLink,
                                   inFront: () -> Bool, disconnect: () -> Void) -> Insertion {
        let encoder = JSONEncoder()
        let decoder = JSONDecoder()
        var permitted = false
        do {
            try server.send(encoder.encode(citation))
            let reply = try decoder.decode(String.self, from: server.receive())
            guard reply == "ready" else { return .refused }
            permitted = inFront()
            try server.send(encoder.encode(permitted))
            switch try decoder.decode(String.self, from: server.receive()) {
            case "written": return .written
            case "refused": return .refused
            default: return .unconfirmed
            }
        } catch {
            disconnect()
            return permitted ? .unconfirmed : .refused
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
    func document(_ command: PickerActionId, format: String?, report: @escaping @MainActor (String) -> Void) {
        var arguments = ["word", command == .wordBibliography ? "bibliography" : "refresh"]
        if command != .wordRefresh, let format { arguments += ["--style", format] }
        run(arguments) { outcome in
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

    private nonisolated static func stopAfterBudget(_ process: Process, milliseconds: Int) -> DispatchWorkItem {
        let stop = DispatchWorkItem {
            if process.isRunning { Darwin.kill(process.processIdentifier, SIGKILL) }
        }
        DispatchQueue.global().asyncAfter(deadline: .now() + .milliseconds(milliseconds), execute: stop)
        return stop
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
                let milliseconds = switch arguments[1] {
                case "setup", "remove": SystemMaintenanceMethod.deadlineMs
                case "status": SettingsReadMethod.deadlineMs
                default: PickerDeliveryReceiptMethod.deadlineMs
                }
                let stop = Self.stopAfterBudget(process, milliseconds: milliseconds)
                defer { stop.cancel() }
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
