import Foundation

/// The Ibis add-on in LibreOffice: Settings hands it to LibreOffice with the bundled
/// `ibis libreoffice setup`, and LibreOffice asks the person before installing it, so
/// nobody needs a terminal and Ibis never changes LibreOffice itself.
@MainActor
final class LibreOfficeAddOn: ObservableObject {
    static let shared = LibreOfficeAddOn()

    /// The Settings row's state id, as `ibis libreoffice status` names it.
    @Published private(set) var state = "needed"
    private var binary: URL?
    private var busy = false

    func start(binary: URL) {
        self.binary = binary
    }

    /// Reads the state again; LibreOffice installs the add-on only once the person confirms there.
    func refresh() {
        run(["status"]) { [weak self] output in self?.state = Self.state(from: output) ?? "needed" }
    }

    /// Opens the add-on in LibreOffice, which asks before it installs.
    func setUp() {
        run(["setup"]) { [weak self] _ in self?.refresh() }
    }

    nonisolated static func state(from output: Data) -> String? {
        let status = try? JSONSerialization.jsonObject(with: output) as? [String: Any]
        return status?["state"] as? String
    }

    private func run(_ arguments: [String], answer: @escaping @MainActor (Data) -> Void) {
        guard let binary, !busy else { return }
        busy = true
        DispatchQueue.global(qos: .userInitiated).async {
            let process = Process()
            let output = Pipe()
            process.executableURL = binary
            process.arguments = ["--json", "libreoffice"] + arguments
            process.standardInput = FileHandle.nullDevice
            process.standardOutput = output
            process.standardError = FileHandle.nullDevice
            var written = Data()
            if (try? process.run()) != nil {
                written = output.fileHandleForReading.readDataToEndOfFile()
                process.waitUntilExit()
            }
            let finished = written
            Task { @MainActor [weak self] in
                self?.busy = false
                answer(finished)
            }
        }
    }
}
