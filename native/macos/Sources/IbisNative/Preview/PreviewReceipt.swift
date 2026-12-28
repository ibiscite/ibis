import Darwin
import Foundation

/// A short-lived, same-user file-open request from the bundled CLI.
final class PreviewReceipt {
    private struct Payload: Decodable {
        let target: PreviewOpenRequest.Target
        let printed: String?
        let find: String?
        let libraryFile: String?

        enum CodingKeys: String, CodingKey {
            case target, printed, find
            case libraryFile = "library_file"
        }
    }

    static let fileExtension = "ibis-preview-request"
    private let descriptor: Int32
    private let payload: Payload

    init?(file: String) {
        let url = URL(fileURLWithPath: file).standardizedFileURL
        let name = url.deletingPathExtension().lastPathComponent
        let suffix = name.dropFirst("ibis-preview-".count)
        let components = suffix.split(separator: "-", omittingEmptySubsequences: false)
        guard url.pathExtension == Self.fileExtension,
              // Resolving drops "/private", whichever way the path was written.
              url.deletingLastPathComponent().resolvingSymlinksInPath().path == "/tmp",
              name.hasPrefix("ibis-preview-"), components.count == 2,
              UInt32(components[0]) != nil, !components[1].isEmpty,
              components[1].utf8.allSatisfy({ (48...57).contains($0) })
        else { return nil }
        let fd = Darwin.open("/private/tmp/" + url.lastPathComponent, O_RDWR | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK)
        guard fd >= 0 else { return nil }
        var info = stat()
        guard flock(fd, LOCK_EX | LOCK_NB) == 0, fstat(fd, &info) == 0, Self.valid(info) else {
            Darwin.close(fd)
            return nil
        }
        let handle = FileHandle(fileDescriptor: fd, closeOnDealloc: false)
        guard let bytes = try? handle.read(upToCount: Int(info.st_size) + 1),
              bytes.count == Int(info.st_size),
              let payload = try? JSONDecoder().decode(Payload.self, from: bytes) else {
            Darwin.close(fd)
            return nil
        }
        // Only a click on the live desktop action may claim a quote. The command
        // may name a saved evidence row's ticket, with nothing else.
        if case let .quote(offer) = payload.target,
           !offer.hasPrefix("evidence-") || payload.printed != nil || payload.find != nil || payload.libraryFile != nil {
            Darwin.close(fd)
            return nil
        }
        descriptor = fd
        self.payload = payload
    }

    deinit { Darwin.close(descriptor) }

    private static func valid(_ info: stat) -> Bool {
        info.st_mode & S_IFMT == S_IFREG && info.st_mode & 0o777 == 0o600 &&
            info.st_uid == geteuid() && info.st_nlink == 1 && (1...65_536).contains(info.st_size)
    }

    func answer(_ open: (PreviewOpenRequest, String?) -> Void) -> Bool {
        var info = stat()
        guard fstat(descriptor, &info) == 0, Self.valid(info) else { return false }
        let request = PreviewOpenRequest(target: payload.target, printed: payload.printed, libraryFile: payload.libraryFile)
        open(request, payload.find)
        let answer = Data("ibis preview\n".utf8)
        let written = answer.withUnsafeBytes { Darwin.pwrite(descriptor, $0.baseAddress, $0.count, 0) }
        return written == answer.count && ftruncate(descriptor, off_t(answer.count)) == 0 && fsync(descriptor) == 0
    }
}
