import Foundation

/// The optional tools run only on copies written inside the current Demo folder.
enum DemoExternal {
    static let word = "com.microsoft.Word"

    static func wordDocument(_ url: URL, source: String) throws {
        guard !FileManager.default.fileExists(atPath: url.path) else { return }
        let draft = url.deletingPathExtension().appendingPathExtension("txt")
        try source.write(to: draft, atomically: true, encoding: .utf8)
        defer { try? FileManager.default.removeItem(at: draft) }
        try run(URL(fileURLWithPath: "/usr/bin/textutil"),
                ["-convert", "docx", "-inputencoding", "UTF-8", "-output", url.path, draft.path],
                in: url.deletingLastPathComponent())
    }

    /// The draft as Pandoc or LaTeX makes it, or nil when that tool is not installed.
    static func rendered(_ source: String, as kind: String, binary: URL, folder: URL) throws -> URL? {
        let process = Process()
        let input = Pipe()
        let output = Pipe()
        process.executableURL = binary
        process.arguments = ["__demo_render", folder.path, kind]
        process.standardInput = input
        process.standardOutput = output
        process.standardError = FileHandle.nullDevice
        try process.run()
        try input.fileHandleForWriting.write(contentsOf: Data(source.utf8))
        try input.fileHandleForWriting.close()
        let made = output.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        if process.terminationStatus == 4 { return nil }
        guard process.terminationStatus == 0 else { throw CocoaError(.executableRuntimeMismatch) }
        return URL(fileURLWithPath: String(decoding: made, as: UTF8.self).trimmingCharacters(in: .newlines))
    }

    static func closeWordDocument(_ url: URL, folder: URL) throws {
        let script = """
            on run argv
              if not (application "Microsoft Word" is running) then return
              set expectedPath to item 1 of argv
              set expectedName to item 2 of argv
              set expectedAlias to ((POSIX file expectedPath) as alias) as text
              tell application "Microsoft Word"
                if not (exists document expectedName) then return
                set d to document expectedName
                set observedPath to full name of d
                if observedPath is not expectedPath and observedPath is not expectedAlias then error number -1728
                close d saving no
              end tell
            end run
            """
        try run(URL(fileURLWithPath: "/usr/bin/osascript"), ["-e", script, url.path, url.lastPathComponent],
                in: folder)
    }

    private static func run(_ tool: URL, _ arguments: [String], in folder: URL) throws {
        let process = Process()
        process.executableURL = tool
        process.arguments = arguments
        process.currentDirectoryURL = folder
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        try process.run()
        let deadline = DispatchWorkItem { if process.isRunning { process.terminate() } }
        DispatchQueue.global().asyncAfter(deadline: .now() + 30, execute: deadline)
        process.waitUntilExit()
        deadline.cancel()
        guard process.terminationStatus == 0 else { throw CocoaError(.executableRuntimeMismatch) }
    }
}
