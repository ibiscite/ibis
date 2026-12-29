import AppKit

@MainActor
enum GoogleDocs {
    private struct Notice: Decodable {
        let id, title, detail, allow, cancel: String
    }

    private struct Answer: Encodable {
        let id: String
        let allow: Bool
    }

    private static var running = false

    /// The listener ends by itself where Google Docs is turned off.
    static func start(binary: URL) {
        guard !running else { return }
        running = true
        let server = Process()
        let input = Pipe()
        let output = Pipe()
        server.executableURL = binary
        server.arguments = ["gdocs", "serve", "--language", PickerWords.language.rawValue]
        server.standardInput = input
        server.standardOutput = output
        server.standardError = FileHandle.nullDevice
        Task {
            defer { running = false }
            do {
                try server.run()
                for try await line in output.fileHandleForReading.bytes.lines {
                    let notice = try JSONDecoder().decode(Notice.self, from: Data(line.utf8))
                    let alert = NSAlert()
                    alert.messageText = notice.title
                    alert.informativeText = notice.detail
                    alert.addButton(withTitle: notice.cancel)
                    alert.addButton(withTitle: notice.allow)
                    NSApp.activate()
                    let allowed = alert.runModal() == .alertSecondButtonReturn
                    var reply = try JSONEncoder().encode(Answer(id: notice.id, allow: allowed))
                    reply.append(10)
                    try input.fileHandleForWriting.write(contentsOf: reply)
                }
            } catch {
                if server.isRunning { server.terminate() }
            }
        }
    }
}
