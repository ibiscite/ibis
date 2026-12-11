import AppKit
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
    private var server: Process?
    private var serverInput: Pipe?

    /// The receipt the picker gives for a paste held for Word: nothing was
    /// written yet, and the citation goes in as a live field after delivery.
    nonisolated static let held = UInt32.max

    func start(binary: URL) {
        self.binary = binary
        startServer()
        refresh()
    }

    func stop() {
        try? serverInput?.fileHandleForWriting.close()
        server?.terminate()
        server = nil
        serverInput = nil
    }

    func refresh() {
        guard !busy else { return }
        run(["word", "status", "--json"]) { [weak self] result in
            guard let self, !self.busy else { return }
            // An older add-in: macOS keeps the command out of Word's container, so the app
            // places the fresh manifest itself, then reads the state again.
            if !self.placedAddIn, Self.placeNewerAddIn(from: result.output) {
                self.placedAddIn = true
                self.refresh()
                return
            }
            var state = Self.state(from: result.output)
            // A server of the app's own that is still starting is not stopped.
            if state == "stopped" {
                if self.server?.isRunning == true { state = "ready" } else { self.startServer() }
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
        try? request.fileHandleForWriting.write(contentsOf: input)
        try? request.fileHandleForWriting.close()
        let deadline = DispatchWorkItem { if process.isRunning { process.terminate() } }
        DispatchQueue.global().asyncAfter(deadline: .now() + 60, execute: deadline)
        let output = answer.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        deadline.cancel()
        guard process.terminationReason == .exit else { return .unconfirmed }
        let outcome = try? JSONSerialization.jsonObject(with: output) as? [String: Any]
        if outcome?["outcome"] as? String == "unconfirmed" { return .unconfirmed }
        if outcome?["outcome"] as? String == "automation" { return .denied }
        guard process.terminationStatus == 0 else { return .refused }
        return outcome?["outcome"] as? String == "written" ? .written : .unconfirmed
    }

    /// Set once a refresh placed the add-in, so a copy macOS refuses is not retried in a loop.
    private var placedAddIn = false

    /// Copies the manifest `ibis word status` names over each add-in file it lists that differs.
    /// The app compares them itself: macOS can keep the command from reading Word's container.
    private static func placeNewerAddIn(from output: Data) -> Bool {
        guard let status = try? JSONSerialization.jsonObject(with: output) as? [String: Any],
              let manifest = status["manifest"] as? String,
              let targets = status["add_in_files"] as? [String], !targets.isEmpty,
              let xml = FileManager.default.contents(atPath: manifest) else { return false }
        var placed = false
        for target in targets where FileManager.default.contents(atPath: target) != xml {
            do {
                try xml.write(to: URL(fileURLWithPath: target), options: .atomic)
                placed = true
            } catch {
                Logger(subsystem: "org.ibiscite.ibis", category: "word").error("Could not update the Word add-in: \(error.localizedDescription, privacy: .public)")
            }
        }
        return placed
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
        guard let binary, server?.isRunning != true else { return }
        let process = Process()
        let input = Pipe()
        process.executableURL = binary
        // The pane speaks the app's interface language.
        process.arguments = ["word", "serve", "--with-app", "--language", PickerWords.language.rawValue]
        process.standardInput = input
        process.standardOutput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        do {
            try process.run()
            server = process
            serverInput = input
        } catch {
            server = nil
            serverInput = nil
        }
    }

    private struct Outcome: Sendable {
        let status: Int32
        let output: Data
        let errors: Data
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
