import Foundation

struct LibraryQuote: Decodable, Sendable {
    let text: String?
    let notice: String
}

enum LibraryEvidenceError: LocalizedError {
    case changed, referenceChanged

    var errorDescription: String? {
        switch self {
        case .changed: PickerWords.text(.libraryPassageChanged)
        case .referenceChanged: PickerWords.text(.libraryReferenceChanged)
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

/// A Library view reads on its own connection, independent of picker turns.
final class LibraryEngine: @unchecked Sendable {
    private let binary: URL
    private let file: URL?
    private let configuration: URL?
    private let queue = DispatchQueue(label: "Ibis Library engine", qos: .userInitiated)
    private var connection: (any EngineLink)?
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
            connection = try connect()
        }
        guard let connection else { throw LinkError.noEngine }
        nextID += 1
        let request = Request(id: nextID, method: method, params: params)
        do {
            try connection.send(JSONEncoder().encode(request))
            let decoder = JSONDecoder()
            while true {
                let reply = try decoder.decode(Reply<Body>.self, from: connection.receive())
                guard reply.jsonrpc == "2.0" else { throw LinkError.invalidFrame }
                if reply.id == nil, reply.method == "ibis/libraryChanged" { continue }
                if reply.id == nil, let error = reply.error {
                    self.connection = nil
                    throw error
                }
                guard reply.id == nextID else { throw LinkError.invalidFrame }
                if let error = reply.error { throw error }
                guard let result = reply.result else { throw LinkError.invalidFrame }
                return result
            }
        } catch let error as Rejected {
            throw error
        } catch {
            self.connection = nil
            throw error
        }
    }

    private func connect() throws -> any EngineLink {
        let selection = [PickerWords.language.rawValue] + (file.map { [$0.path] } ?? [])
        return try EngineProcess(binary: binary, configuration: configuration,
                                 arguments: ["__library_daemon"] + selection)
    }
}
