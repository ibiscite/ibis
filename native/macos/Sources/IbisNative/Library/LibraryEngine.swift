import Darwin
import Foundation

struct LibrarySource: Hashable, Sendable {
    let item: ItemRef
    let title: String
    let citeFingerprint: String
}

struct LibraryAttachment: Hashable, Identifiable, Sendable {
    let id: String
    let title: String?
    let text: LibraryAttachmentText
    fileprivate let source: LibrarySource
}

enum LibraryAttachmentText: String, Hashable, Sendable {
    case available
    case notIndexed = "not-indexed"
    case noFile = "no-file"
    case notYet = "not-yet"
    case tooLarge = "too-large"
    case missing
    case notLocal = "not-local"
    case notPdf = "not-pdf"
    case damaged
    case timedOut = "timed-out"
    case unknown

    var canSearch: Bool { self == .available }

    var unavailableReason: LocalizedStringResource? {
        switch self {
        case .available: nil
        case .notIndexed: "PDF text hasn’t been indexed"
        case .noFile: "No local PDF file"
        case .notYet, .unknown: "PDF text unavailable"
        case .tooLarge: "PDF too large to search"
        case .missing: "PDF file missing"
        case .notLocal: "PDF can’t be read as a local file"
        case .notPdf: "File isn’t a PDF"
        case .damaged: "PDF is damaged"
        case .timedOut: "Reading PDF text timed out"
        }
    }
}

struct LibraryPassage: Decodable, Equatable, Sendable {
    let pdfPage: UInt32?
    let citePage: String?
    let text: String

    enum CodingKeys: String, CodingKey {
        case pdfPage = "pdf_page"
        case citePage = "cite_page"
        case text
    }
}

struct LibraryPassageSearch: Hashable, Sendable {
    let attachment: LibraryAttachment
    let query: String
}

struct LibraryMatch: Sendable {
    let passage: LibraryPassage
    let readerAnchor: ReaderAnchor?
    fileprivate let search: LibraryPassageSearch
}

struct LibraryPassages: Sendable {
    let matches: [LibraryMatch]
    let complete: Bool
}

struct LibraryPagePreview: Decodable, Sendable {
    let pdfPage: UInt32?
    let citePage: String?
    let text: String
    let cut: Bool?

    enum CodingKeys: String, CodingKey {
        case pdfPage = "pdf_page"
        case citePage = "cite_page"
        case text, cut
    }
}

enum LibraryEvidenceError: LocalizedError {
    case changed, referenceChanged, noPrintedPage, noPhysicalPage

    var errorDescription: String? {
        switch self {
        case .changed: "This PDF or passage has changed. Search again to find it."
        case .referenceChanged: "This reference has changed. Find it in the picker and open Library again."
        case .noPrintedPage: "Ibis couldn’t verify a printed page for this passage."
        case .noPhysicalPage: "Ibis couldn’t determine where this passage is in the PDF."
        }
    }
}

/// The picker connection only accepts picker methods. This connection uses the
/// bundled engine's public reading API over its standard frame protocol.
final class LibraryEngine: @unchecked Sendable {
    private let binary: URL
    private let file: URL
    private let configuration: URL?
    private let reader: ReaderClient?
    private let queue = DispatchQueue(label: "Ibis Library engine", qos: .userInitiated)
    private var connection: Connection?
    private var nextID: UInt64 = 0

    init(binary: URL, file: URL, configuration: URL? = nil, reader: ReaderClient? = nil) {
        self.binary = binary
        self.file = file
        self.configuration = configuration
        self.reader = reader
    }

    func attachments(of source: LibrarySource) async throws -> [LibraryAttachment] {
        struct Outline: Encodable {
            struct Selector: Encodable {
                let by = "id"
                let value: ItemRef
            }
            let item: Selector
        }
        struct OutlineResult: Decodable {
            struct Attachment: Decodable {
                let id: String
                let title: String?
                let mediaType: String?
                let text: String

                enum CodingKeys: String, CodingKey {
                    case id, title, text
                    case mediaType = "media_type"
                }
            }
            let attachments: [Attachment]
        }

        let result: OutlineResult = try await call("outline", Outline(item: .init(value: source.item)))
        return result.attachments.compactMap { attachment in
            let text = LibraryAttachmentText(rawValue: attachment.text) ?? .unknown
            guard text.canSearch || attachment.mediaType?.caseInsensitiveCompare("application/pdf") == .orderedSame
            else { return nil }
            return LibraryAttachment(id: attachment.id, title: attachment.title, text: text, source: source)
        }
    }

    func find(_ search: LibraryPassageSearch) async throws -> LibraryPassages {
        if let reader {
            do {
                let result = try await reader.find(attachment: search.attachment.id, query: search.query)
                return LibraryPassages(matches: result.found.passages.map {
                    LibraryMatch(passage: $0, readerAnchor: result.anchor, search: search)
                }, complete: result.found.complete)
            } catch let failure as ReaderFailure where failure.code == "not-found" {
                throw LibraryEvidenceError.changed
            } catch let failure as ReaderFailure where ["source-unavailable", "resource-limit"].contains(failure.code) {
                try Task.checkCancellation()
            } catch is DaemonError {
                try Task.checkCancellation()
            }
        }
        return try await findText(search)
    }

    private func findText(_ search: LibraryPassageSearch) async throws -> LibraryPassages {
        struct Find: Encodable {
            let attachment: String
            let query: String
        }
        struct FindResult: Decodable {
            let attachment: String
            let passages: [LibraryPassage]
            let complete: Bool
        }

        let id = search.attachment.id
        do {
            let result: FindResult = try await call("find-in", Find(attachment: id, query: search.query))
            guard result.attachment == id else { throw DaemonError.invalidFrame }
            return LibraryPassages(matches: result.passages.map { LibraryMatch(passage: $0, readerAnchor: nil, search: search) },
                                   complete: result.complete)
        } catch let rejection as Rejected where rejection.attachmentChanged {
            throw LibraryEvidenceError.changed
        }
    }

    func preview(_ match: LibraryMatch) async throws -> LibraryPagePreview {
        struct Read: Encodable {
            let attachment: String
            let firstPage: UInt32
            let lastPage: UInt32

            enum CodingKeys: String, CodingKey {
                case attachment
                case firstPage = "first_page"
                case lastPage = "last_page"
            }
        }
        struct ReadResult: Decodable {
            let attachment: String
            let pages: [LibraryPagePreview]
        }

        guard let page = match.passage.pdfPage, page > 0 else { throw LibraryEvidenceError.noPhysicalPage }
        let id = match.search.attachment.id
        do {
            let result: ReadResult = try await call("read", Read(attachment: id, firstPage: page, lastPage: page))
            guard result.attachment == id, let preview = result.pages.first, preview.pdfPage == page,
                  preview.citePage == match.passage.citePage else { throw LibraryEvidenceError.changed }
            return preview
        } catch let rejection as Rejected where rejection.attachmentChanged {
            throw LibraryEvidenceError.changed
        }
    }

    func cite(_ match: LibraryMatch) async throws -> String {
        struct Cite: Encodable {
            struct Item: Encodable {
                let item: ItemRef
                let expectedCite: String
                let locator: Locator

                enum CodingKeys: String, CodingKey {
                    case item, locator
                    case expectedCite = "expected_cite"
                }
            }

            struct Output: Encodable {
                let kind = "csl"
                let style = "apa"
            }

            let items: [Item]
            let output = Output()
            let strict = true
        }
        struct Citation: Decodable {
            let text: String
        }

        guard let printedPage = match.passage.citePage else { throw LibraryEvidenceError.noPrintedPage }
        try await confirm(match)
        let source = match.search.attachment.source
        let item = Cite.Item(item: source.item, expectedCite: source.citeFingerprint,
                             locator: Locator(term: .page, value: printedPage))
        do {
            let citation: Citation = try await call("cite", Cite(items: [item]))
            return citation.text
        } catch let rejection as Rejected where rejection.data?.strictCause?.error == "changed-item" {
            throw LibraryEvidenceError.referenceChanged
        }
    }

    private func confirm(_ match: LibraryMatch) async throws {
        if let anchor = match.readerAnchor, let reader {
            do {
                let current = try await reader.find(attachment: match.search.attachment.id, query: match.search.query)
                guard current.anchor == anchor, current.found.passages.contains(match.passage) else {
                    throw LibraryEvidenceError.changed
                }
            } catch let failure as ReaderFailure where ["not-found", "source-unavailable"].contains(failure.code) {
                throw LibraryEvidenceError.changed
            }
            return
        }
        // Text-only matches are confirmed against the same evidence path.
        let current = try await findText(match.search)
        guard current.matches.contains(where: { $0.passage == match.passage }) else {
            throw LibraryEvidenceError.changed
        }
    }

    private struct Request<Params: Encodable>: Encodable {
        let jsonrpc = "2.0"
        let id: UInt64
        let method: String
        let params: Params
    }

    private struct Reply<Body: Decodable>: Decodable {
        let jsonrpc: String
        let id: UInt64?
        let method: String?
        let result: Body?
        let error: Rejected?
    }

    private struct Rejected: Decodable, LocalizedError {
        struct Details: Decodable {
            struct StrictCause: Decodable {
                let error: String?
            }

            let code: String
            let reason: String?
            let strictCause: StrictCause?

            enum CodingKeys: String, CodingKey {
                case code, reason
                case strictCause = "strict_cause"
            }
        }
        let data: Details?
        let message: String
        var errorDescription: String? { message }
        var attachmentChanged: Bool {
            data?.code == "not-found" || data?.reason == "no-attachment-text"
        }
    }

    private func call<Params: Encodable & Sendable, Body: Decodable & Sendable>(
        _ method: String, _ params: Params
    ) async throws -> Body {
        try Task.checkCancellation()
        let result: Body = try await withCheckedThrowingContinuation { continuation in
            queue.async {
                continuation.resume(with: Result { try self.exchange(method, params) })
            }
        }
        try Task.checkCancellation()
        return result
    }

    private func exchange<Params: Encodable, Body: Decodable>(_ method: String, _ params: Params) throws -> Body {
        if connection == nil {
            connection = try Connection(binary: binary, file: file, configuration: configuration)
        }
        guard let connection else { throw DaemonError.noEngine }
        nextID += 1
        let request = Request(id: nextID, method: method, params: params)
        do {
            try connection.frames.send(JSONEncoder().encode(request))
            let decoder = JSONDecoder()
            while true {
                let reply = try decoder.decode(Reply<Body>.self, from: connection.frames.receive())
                guard reply.jsonrpc == "2.0" else { throw DaemonError.invalidFrame }
                if reply.id == nil, reply.method == "ibis/libraryChanged" { continue }
                if reply.id == nil, let error = reply.error {
                    self.connection = nil
                    throw error
                }
                guard reply.id == nextID else { throw DaemonError.invalidFrame }
                if let error = reply.error { throw error }
                guard let result = reply.result else { throw DaemonError.invalidFrame }
                return result
            }
        } catch let error as Rejected {
            throw error
        } catch {
            self.connection = nil
            throw error
        }
    }

    private final class Connection {
        let frames: Frames
        private let process = Process()
        private let input = Pipe()
        private let output = Pipe()

        init(binary: URL, file: URL, configuration: URL?) throws {
            process.executableURL = binary
            process.arguments = ["--file", file.path, "serve", "--stdio"]
            process.standardInput = input
            process.standardOutput = output
            process.standardError = FileHandle.nullDevice
            if let configuration {
                process.environment = ProcessInfo.processInfo.environment
                process.environment?["IBIS_CONFIG_DIR"] = configuration.path
            }
            let send = input.fileHandleForWriting.fileDescriptor
            let receive = output.fileHandleForReading.fileDescriptor
            for descriptor in [send, receive] {
                guard fcntl(descriptor, F_SETFD, FD_CLOEXEC) == 0 else { throw DaemonError.noEngine }
            }
            guard fcntl(send, F_SETNOSIGPIPE, 1) == 0 else { throw DaemonError.noEngine }
            frames = Frames(input: receive, output: send)
            frames.readLimit = 30_000
            try process.run()
        }

        deinit {
            try? input.fileHandleForWriting.close()
            if process.isRunning { process.terminate() }
            try? output.fileHandleForReading.close()
        }
    }
}
