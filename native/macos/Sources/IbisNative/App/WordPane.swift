import AppKit
import Foundation

/// The Ibis pane in Word: Settings sets it up with the bundled `ibis word setup`,
/// and the app runs `ibis word serve` for as long as it runs, so nobody needs a
/// terminal. The server stops when its standard input closes, so it ends with the
/// app even after a crash.
@MainActor
final class WordPane: ObservableObject {
    static let shared = WordPane()

    /// The Settings row's state id: ready, needed, working, removing or no-word.
    @Published private(set) var state = "needed"
    private var binary: URL?
    private var server: Process?
    private var serverInput: Pipe?

    /// The receipt the picker gives for a paste held for Word: nothing was
    /// written yet, and the citation goes in as a live field after delivery.
    nonisolated static let held = UInt32.max

    /// The bundled engine, for the picker's live citations off the main thread.
    /// Set once at launch, before the picker can deliver.
    nonisolated(unsafe) private static var engine: URL?

    func start(binary: URL) {
        self.binary = binary
        Self.engine = binary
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
            self.state = Self.state(from: result.output)
        }
    }

    /// macOS asks for the account's password or Touch ID before it trusts the certificate.
    func setUp() {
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

    /// A picker command on the front Word document. A bibliography in a
    /// document with no style yet, and a restyle, use the picker's format.
    func document(_ command: PickerActionId, format: String?) {
        var arguments = ["word", command == .wordBibliography ? "bibliography" : "refresh"]
        if command != .wordRefresh, let format { arguments += ["--style", format] }
        run(arguments) { result in
            if result.status != 0 { Self.explain(result.errors) }
        }
    }

    /// Puts the picker's citation into the front Word document as a live field.
    /// True only when Word holds it now; otherwise the picker pastes the text. The first time, macOS
    /// asks whether Ibis may control Word, so the wait is long.
    nonisolated static func insert(_ citation: PickerWordCitation) -> Bool {
        guard let binary = engine, let input = try? JSONEncoder().encode(citation) else { return false }
        let process = Process()
        let request = Pipe()
        let answer = Pipe()
        process.executableURL = binary
        process.arguments = ["word", "insert", "--with-app"]
        process.standardInput = request
        process.standardOutput = answer
        process.standardError = FileHandle.nullDevice
        guard (try? process.run()) != nil else { return false }
        try? request.fileHandleForWriting.write(contentsOf: input)
        try? request.fileHandleForWriting.close()
        let deadline = DispatchWorkItem { if process.isRunning { process.terminate() } }
        DispatchQueue.global().asyncAfter(deadline: .now() + 60, execute: deadline)
        let output = answer.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        deadline.cancel()
        guard process.terminationStatus == 0,
              let outcome = try? JSONSerialization.jsonObject(with: output) as? [String: Any] else { return false }
        return outcome["outcome"] as? String == "written"
    }

    private static func state(from output: Data) -> String {
        guard let status = try? JSONSerialization.jsonObject(with: output) as? [String: Any] else { return "needed" }
        if status["ready"] as? Bool == true { return "ready" }
        return status["word"] as? Bool == false ? "no-word" : "needed"
    }

    /// The command's own sentence, without the program's name in front.
    private static func explain(_ errors: Data) {
        let lines = String(decoding: errors, as: UTF8.self).split(whereSeparator: \.isNewline)
        guard let last = lines.last else { return }
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = String(last.hasPrefix("ibis: ") ? last.dropFirst(6) : last)
        alert.runModal()
    }

    private func startServer() {
        guard let binary, server?.isRunning != true else { return }
        let process = Process()
        let input = Pipe()
        process.executableURL = binary
        process.arguments = ["word", "serve", "--with-app"]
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
