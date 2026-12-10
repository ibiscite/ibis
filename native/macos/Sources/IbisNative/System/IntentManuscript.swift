import AppIntents
import Darwin
import Foundation

/// Shortcuts can hand us either a security-scoped URL or the contents of a
/// file. Keep the URL grant or temporary copy alive through the engine reply.
@MainActor
func withManuscript<T>(_ file: IntentFile, perform: (URL) async throws -> T) async throws -> T {
    if let url = file.fileURL, url.isFileURL, !url.pathExtension.isEmpty {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        return try await perform(url)
    }
    let ext = URL(fileURLWithPath: file.filename).pathExtension.lowercased()
    guard (1...12).contains(ext.utf8.count), ext.utf8.allSatisfy({ (97...122).contains($0) || (48...57).contains($0) })
    else { throw SystemActionError.invalidFile }
    let bytes = file.data
    guard bytes.count <= 64 * 1024 * 1024 else { throw SystemActionError.invalidFile }
    let manager = FileManager.default
    // On macOS the temporary directory can be spelled through /var. Give
    // the engine the real directory for this copy Ibis creates itself.
    guard let path = realpath(manager.temporaryDirectory.path, nil) else { throw SystemActionError.invalidFile }
    defer { free(path) }
    let directory = URL(fileURLWithPath: String(cString: path), isDirectory: true)
        .appendingPathComponent("ibis-intent-\(UUID().uuidString)", isDirectory: true)
    try manager.createDirectory(at: directory, withIntermediateDirectories: false, attributes: [.posixPermissions: 0o700])
    defer { try? manager.removeItem(at: directory) }
    let url = directory.appendingPathComponent("manuscript").appendingPathExtension(ext)
    try bytes.write(to: url)
    return try await perform(url)
}
