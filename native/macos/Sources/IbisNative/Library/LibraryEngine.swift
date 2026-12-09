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
    case noText = "no-text"
    case timedOut = "timed-out"
    case unknown

    var canSearch: Bool { self == .available }

    var unavailableReason: String? {
        let word: PickerWord
        switch self {
        case .available: return nil
        case .notIndexed: word = .libraryPdfNotIndexed
        case .noFile: word = .libraryNoLocalPdf
        case .notYet, .unknown: word = .libraryPdfTextUnavailable
        case .tooLarge: word = .libraryPdfTooLarge
        case .missing: word = .libraryPdfMissing
        case .notLocal: word = .libraryPdfNotLocal
        case .notPdf: word = .libraryFileNotPdf
        case .damaged: word = .libraryPdfDamaged
        case .noText: word = .libraryPdfNoText
        case .timedOut: word = .libraryPdfTimedOut
        }
        return PickerWords.text(word)
    }
}

struct LibraryPassage: Decodable, Equatable, Sendable {
    let pdfPage: UInt32?
    let citePage: String?
    let text: String
    let quote: String

    enum CodingKeys: String, CodingKey {
        case pdfPage = "pdf_page"
        case citePage = "cite_page"
        case text, quote
    }
}

struct LibraryPassageSearch: Hashable, Sendable {
    let attachment: LibraryAttachment
    let query: String
}

struct LibraryMatch: Sendable {
    let passage: LibraryPassage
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

struct LibraryQuote: Decodable, Sendable {
    let text: String?
    let notice: String
}

enum LibraryEvidenceError: LocalizedError {
    case changed, referenceChanged, noPhysicalPage

    var errorDescription: String? {
        switch self {
        case .changed: PickerWords.text(.libraryPassageChanged)
        case .referenceChanged: PickerWords.text(.libraryReferenceChanged)
        case .noPhysicalPage: PickerWords.text(.libraryNoPhysicalPage)
        }
    }
}

struct LibraryReferenceMatch: Decodable, Sendable {
    struct Display: Decodable, Sendable {
        let title: String
        let byline: String
        let matchReasons: [String]

        enum CodingKeys: String, CodingKey {
            case title, byline
            case matchReasons = "match_reasons"
        }
    }

    let item: ItemRef
    let display: Display

    init(from decoder: Decoder) throws {
        struct Hit: Decodable {
            let display: Display
            let item: Object
            struct Object: Decodable {
                let object: Payload
                struct Payload: Decodable {
                    let data: Identity
                    struct Identity: Decodable { let id: ItemRef }
                }
            }
        }
        let hit = try Hit(from: decoder)
        self.item = hit.item.object.data.id
        self.display = hit.display
    }
}

/// The picker connection only accepts picker methods. This connection uses the
/// bundled engine's public reading API over its standard frame protocol.
final class LibraryEngine: @unchecked Sendable {
    private let binary: URL
    private let file: URL?
    private let configuration: URL?
    private let queue = DispatchQueue(label: "Ibis Library engine", qos: .userInitiated)
    private var connection: Connection?
    private var nextID: UInt64 = 0

    init(binary: URL, file: URL?, configuration: URL? = nil) {
        self.binary = binary
        self.file = file
        self.configuration = configuration
    }

    func search(_ query: String, language: Language) async throws -> [LibraryReferenceMatch] {
        struct Search: Encodable, Sendable {
            let query: String
            let display: Language
            let limit = 20
        }
        struct Results: Decodable, Sendable { let hits: [LibraryReferenceMatch] }
        let result: Results = try await call("search", Search(query: query, display: language))
        return result.hits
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

        let result: OutlineResult = try await call("attachments", Outline(item: .init(value: source.item)))
        return result.attachments.compactMap { attachment in
            let text = LibraryAttachmentText(rawValue: attachment.text) ?? .unknown
            guard text.canSearch || attachment.mediaType?.caseInsensitiveCompare("application/pdf") == .orderedSame
            else { return nil }
            return LibraryAttachment(id: attachment.id, title: attachment.title, text: text, source: source)
        }
    }

    func find(_ search: LibraryPassageSearch) async throws -> LibraryPassages {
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
            let result: FindResult = try await call("find", Find(attachment: id, query: search.query))
            guard result.attachment == id else { throw DaemonError.invalidFrame }
            return LibraryPassages(matches: result.passages.map { LibraryMatch(passage: $0, search: search) },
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

    func quote(_ match: LibraryMatch, page: String? = nil) async throws -> LibraryQuote {
        guard let pdfPage = match.passage.pdfPage else { throw LibraryEvidenceError.noPhysicalPage }
        let attachment = match.search.attachment
        return try await quote(attachment: attachment.id, text: match.passage.quote, pdfPage: pdfPage,
                               page: page, citeFingerprint: attachment.source.citeFingerprint)
    }

    /// Words that run on to the next PDF page name it, with its printed page when the reader knows one.
    func quote(attachment: String, text: String, pdfPage: UInt32, page: String?, citeFingerprint: String,
               style: String? = nil, nextPage: (pdfPage: UInt32, printed: String?)? = nil) async throws -> LibraryQuote {
        struct Quote: Encodable {
            let attachment: String
            let quote: String
            let pdfPage: UInt32
            let page: String?
            let lastPdfPage: UInt32?
            let lastPage: String?
            let expectedCite: String
            let style: String?

            enum CodingKeys: String, CodingKey {
                case attachment, quote, page, style
                case pdfPage = "pdf_page"
                case lastPdfPage = "last_pdf_page"
                case lastPage = "last_page"
                case expectedCite = "expected_cite"
            }
        }

        do {
            return try await call("quote", Quote(attachment: attachment, quote: text, pdfPage: pdfPage, page: page,
                                                lastPdfPage: nextPage?.pdfPage, lastPage: nextPage?.printed,
                                                expectedCite: citeFingerprint, style: style))
        } catch let rejection as Rejected where rejection.data?.strictCause?.error == "changed-item" {
            throw LibraryEvidenceError.referenceChanged
        } catch let rejection as Rejected where rejection.attachmentChanged {
            throw LibraryEvidenceError.changed
        }
    }

    /// Zotero's own link to one of a reference's PDFs, opening at a PDF page.
    func zoteroLink(item: ItemRef, attachment: String, pdfPage: UInt32) async throws -> String {
        struct Link: Encodable {
            struct Selector: Encodable {
                let by = "id"
                let value: ItemRef
            }
            struct Target: Encodable {
                let kind = "pdf"
                let attachment: String
                let page: UInt32
            }
            let item: Selector
            let target: Target
        }
        struct Opened: Decodable { let uri: String }

        let opened: Opened = try await call("zotero-link", Link(item: .init(value: item),
                                                              target: .init(attachment: attachment, page: pdfPage)))
        return opened.uri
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

        init(binary: URL, file: URL?, configuration: URL?) throws {
            process.executableURL = binary
            // The engine words its notices, such as where a quote was found, in the app's language.
            process.arguments = (file.map { ["--file", $0.path, "serve", "--stdio"] }
                ?? ["serve", "--stdio", "--picker-profile"]) + ["--language", PickerWords.language.rawValue]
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
