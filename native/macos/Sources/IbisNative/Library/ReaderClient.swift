import CryptoKit
import Foundation

struct ReaderAnchor: Equatable, Sendable {
    let attachment: String
    let generation: String
}

struct ReaderMatches: Decodable, Sendable {
    struct Found: Decodable, Sendable {
        let attachment: String
        let passages: [LibraryPassage]
        let complete: Bool
    }

    let generation: String
    let found: Found

    var anchor: ReaderAnchor { ReaderAnchor(attachment: found.attachment, generation: generation) }
}

struct ReaderPageHeader: Codable, Sendable {
    let generation: String
    let load: UInt64
    let page: UInt32
    let totalPages: UInt32
    let citePage: String?
    let byteCount: Int

    enum CodingKeys: String, CodingKey {
        case generation, load, page
        case totalPages = "total_pages"
        case citePage = "cite_page"
        case byteCount = "byte_count"
    }
}

struct ReaderFailure: Decodable, LocalizedError {
    let code: String

    var errorDescription: String? {
        if code == "resource-limit" { return String(localized: "PDF preview is busy. Try again.") }
        return String(localized: "Ibis couldn’t verify this PDF right now.")
    }
}

struct ReaderClient: Sendable {
    let binary: URL
    let file: URL
    let configuration: URL?

    private struct Request<Command: Encodable & Sendable>: Encodable, Sendable {
        let file: String
        let command: Command
    }

    private struct Reply<Body: Decodable>: Decodable {
        let body: Body?
        let error: ReaderFailure?

        enum CodingKeys: String, CodingKey {
            case body = "Ok"
            case error = "Err"
        }
    }

    func find(attachment: String, query: String) async throws -> ReaderMatches {
        struct Find: Encodable, Sendable {
            let kind = "find"
            let attachment: String
            let query: String
        }
        return try await run(Find(attachment: attachment, query: query)) { socket in
            try Self.response(ReaderMatches.self, on: socket)
        }
    }

    func page(_ anchor: ReaderAnchor, load: UInt64, passage: LibraryPassage) async throws -> (ReaderPageHeader, Data, Data) {
        struct Load: Encodable, Sendable {
            struct Page: Encodable, Sendable {
                let attachment: String
                let generation: String
                let load: UInt64
                let page: UInt32
            }
            let kind = "page"
            let page: Page
        }

        guard let physical = passage.pdfPage, physical > 0 else { throw LibraryEvidenceError.noPhysicalPage }
        return try await run(Load(page: .init(attachment: anchor.attachment, generation: anchor.generation,
                                              load: load, page: physical))) { socket in
            let header = try Self.response(ReaderPageHeader.self, on: socket)
            guard header.generation == anchor.generation, header.load == load, header.page == physical,
                  header.page <= header.totalPages, header.totalPages <= 10_000, header.citePage == passage.citePage else {
                throw LibraryEvidenceError.changed
            }
            let bytes = try socket.receiveBytes(count: header.byteCount)
            return (header, bytes, Data(SHA256.hash(data: bytes)))
        }
    }

    private static func response<Body: Decodable>(_ type: Body.Type, on socket: DaemonSocket) throws -> Body {
        let reply = try JSONDecoder().decode(Reply<Body>.self, from: socket.receive())
        if let error = reply.error { throw error }
        guard let body = reply.body else { throw DaemonError.invalidFrame }
        return body
    }

    private func run<Command: Encodable & Sendable, Output: Sendable>(
        _ command: Command, read: @escaping @Sendable (DaemonSocket) throws -> Output
    ) async throws -> Output {
        let load = ReaderConnection()
        return try await withTaskCancellationHandler {
            let result: Output = try await withCheckedThrowingContinuation { continuation in
                DispatchQueue.global(qos: .userInitiated).async {
                    continuation.resume(with: Result {
                        let endpoint = try DaemonEndpoint(binary: binary, configuration: configuration, reader: true)
                        let socket = try DaemonSocket(endpoint)
                        try load.attach(socket)
                        defer { load.detach() }
                        let request = Request(file: file.path, command: command)
                        try socket.send(JSONEncoder().encode(request))
                        return try read(socket)
                    })
                }
            }
            try Task.checkCancellation()
            return result
        } onCancel: {
            load.cancel()
        }
    }
}

/// Cancellation may arrive before endpoint discovery finishes or while a
/// blocking read is in progress. Keep the descriptor alive until that read exits.
private final class ReaderConnection: @unchecked Sendable {
    private let lock = NSLock()
    private var socket: DaemonSocket?
    private var cancelled = false

    func attach(_ socket: DaemonSocket) throws {
        try lock.withLock {
            guard !cancelled else { throw CancellationError() }
            self.socket = socket
        }
    }

    func detach() { lock.withLock { socket = nil } }

    func cancel() {
        lock.withLock {
            cancelled = true
            socket?.cancel()
        }
    }
}
