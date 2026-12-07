import Foundation

/// The optional tools run only on copies written inside the current Demo folder.
enum DemoExternal {
    static let word = "com.microsoft.Word"

    static func executable(_ name: String, setting: String) -> URL? {
        let environment = ProcessInfo.processInfo.environment
        if let path = environment[setting] {
            guard path.hasPrefix("/"), FileManager.default.isExecutableFile(atPath: path) else { return nil }
            return URL(fileURLWithPath: path)
        }
        let local = ["/opt/homebrew/bin", "/usr/local/bin", "/Library/TeX/texbin"]
        let paths = (environment["PATH"] ?? "").split(separator: ":").map(String.init) + local
        return paths.lazy.filter { $0.hasPrefix("/") }
            .map { URL(fileURLWithPath: $0, isDirectory: true).appendingPathComponent(name) }
            .first { FileManager.default.isExecutableFile(atPath: $0.path) }
    }

    static func wordDocument(_ url: URL, source: String) throws {
        guard !FileManager.default.fileExists(atPath: url.path) else { return }
        let draft = url.deletingPathExtension().appendingPathExtension("txt")
        try source.write(to: draft, atomically: true, encoding: .utf8)
        defer { try? FileManager.default.removeItem(at: draft) }
        try run(URL(fileURLWithPath: "/usr/bin/textutil"),
                ["-convert", "docx", "-inputencoding", "UTF-8", "-output", url.path, draft.path],
                in: url.deletingLastPathComponent())
    }

    static func markdown(_ source: String, tool: URL, library: URL, folder: URL) throws -> URL {
        let output = try previewFolder(inside: folder)
        try source.write(to: output.appendingPathComponent("notes.md"), atomically: true, encoding: .utf8)
        guard var records = try JSONSerialization.jsonObject(with: Data(contentsOf: library)) as? [[String: Any]] else {
            throw CocoaError(.fileReadCorruptFile)
        }
        // Pandoc resolves an @key against CSL JSON's id.
        for index in records.indices {
            guard let key = records[index]["citation-key"] as? String else { throw CocoaError(.fileReadCorruptFile) }
            records[index]["id"] = key
        }
        let references = output.appendingPathComponent("References.json")
        try JSONSerialization.data(withJSONObject: records).write(to: references, options: .atomic)
        try run(tool, ["--sandbox", "--from=markdown-raw_html", "--standalone", "--citeproc",
                       "--bibliography", references.path, "--metadata", "pagetitle=Ibis Demo",
                       "--output", "Notes.html", "notes.md"], in: output)
        return output.appendingPathComponent("Notes.html")
    }

    static func latex(_ source: String, tool: URL, binary: URL, library: URL, folder: URL) throws -> URL {
        let output = try previewFolder(inside: folder)
        let chapter = output.appendingPathComponent("Chapter.tex")
        let bibliography = output.appendingPathComponent("references.bib")
        struct Reference: Decodable {
            let key: String
            enum CodingKeys: String, CodingKey { case key = "citation-key" }
        }
        let keys = try JSONDecoder().decode([Reference].self, from: Data(contentsOf: library))
        let list = output.appendingPathComponent("keys.txt")
        try keys.map(\.key).joined(separator: "\n").write(to: list, atomically: true, encoding: .utf8)
        try run(binary, ["bib", "export", "--keys-from", list.path, "--bibtex",
                         "--file", library.path, "--to", bibliography.path],
                in: output, environment: ["IBIS_CONFIG_DIR": folder.path])
        let printable = #"""
            \documentclass[11pt]{article}
            \usepackage[round]{natbib}
            \begin{document}
            \#(source)
            \bibliographystyle{plainnat}
            \bibliography{references}
            \end{document}
            """#
        try printable.write(to: chapter, atomically: true, encoding: .utf8)
        let system = ProcessInfo.processInfo.environment
        let toolDirectory = tool.deletingLastPathComponent().path
        try run(tool, ["-norc", "-pdf", "-interaction=nonstopmode", "-halt-on-error",
                       "-pdflatex=pdflatex -no-shell-escape %O %S", "Chapter.tex"], in: output,
                environment: ["PATH": "\(toolDirectory):/Library/TeX/texbin:\(system["PATH"] ?? "/usr/bin:/bin")",
                              "TEXMFHOME": output.path, "TEXMFCONFIG": output.path,
                              "TEXMFVAR": output.path, "openin_any": "p", "openout_any": "p"])
        return output.appendingPathComponent("Chapter.pdf")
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

    private static func previewFolder(inside folder: URL) throws -> URL {
        let preview = folder.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: preview, withIntermediateDirectories: false)
        return preview
    }

    private static func run(_ tool: URL, _ arguments: [String], in folder: URL,
                            environment: [String: String] = [:]) throws {
        let process = Process()
        process.executableURL = tool
        process.arguments = arguments
        process.currentDirectoryURL = folder
        process.environment = ProcessInfo.processInfo.environment.merging(environment) { _, value in value }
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
