import AppKit

struct PreviewOpenRequest {
    typealias Target = PreviewWireTargetRequest

    let target: Target
    var printed: String? = nil
    /// The search that found the reference. The PDF opens at its words.
    var words: String? = nil
    var libraryFile: String? = nil
    var peek: UInt64? = nil
    var handoff: PreviewWireAnchor? = nil
    /// Quick Look was to cite a page whose number only a person can read.
    var asksPage = false

    func withLibraryFallback(_ path: String?) -> Self {
        if case .quote = target { return Self(target: target) }
        if case .file = target { return self }
        var request = self
        request.libraryFile = libraryFile ?? path
        return request
    }

    var recent: Self? {
        if case .quote = target { return nil }
        return Self(target: target, libraryFile: libraryFile)
    }
}

extension PreviewWireTargetRequest {
    static func item(_ item: ItemRef) -> Self { .item(attachment: nil, item: .id(value: item)) }
    static func file(_ url: URL) -> Self { .file(path: url.path) }
}

struct PreviewDocumentHandle: Hashable, Sendable {
    let id: UInt64
    let generation: UInt64
}

struct PreviewDocumentInfo {
    let doc: PreviewDocumentHandle
    let identity: String
    let handleKey: String
    var title: String
    var authors: String?
    var year: String?
    var reference: ItemRef?
    let pages: Int
    let first: PreviewPageInfo?
    func matches(_ other: PreviewDocumentInfo) -> Bool {
        !identity.isEmpty && identity == other.identity
    }

    var openAt: PreviewPlace { PreviewPlace(anchor.place) }
    /// What to offer when the requested printed page is not one page.
    let choose: PreviewWirePageChoices?
    /// What to say when this may not be the page with the search's words.
    let passage: String?
    var anchor: PreviewWireAnchor
    let peekOpenLabel: String?
    var linkLabel: String?
    /// What this PDF offers. The newest list counts, whichever answer brought it.
    var menu: [PreviewWireCommand]

    func offers(_ action: PreviewAction) -> Bool { menu.contains { $0.action == action } }

    init(_ value: PreviewWireDocument, generation: UInt64) {
        doc = PreviewDocumentHandle(id: value.doc, generation: generation)
        identity = value.identity
        handleKey = value.handleKey
        pages = Int(value.pages)
        title = value.title
        authors = value.authors
        year = value.year
        reference = value.reference
        first = value.first.map(PreviewPageInfo.init)
        choose = value.choose
        passage = value.passage
        anchor = value.anchor
        peekOpenLabel = value.peekOpenLabel
        linkLabel = value.linkLabel
        menu = value.menu
    }

    mutating func applyLink(_ reply: PreviewWireReply, in opened: PreviewDocumentHandle) {
        guard doc == opened, self.reference == nil,
              case .linked(let authors, let id, let menu, let reference, _, let title, let year) = reply,
              id == doc.id else { return }
        self.reference = reference
        self.title = title
        self.authors = authors
        self.year = year
        self.menu = menu
        linkLabel = nil
    }
}

struct PreviewPageInfo: Equatable {
    let citeLabel: String
    let menu: [PreviewWireCommand]
    let reader: PickerReaderPage?
    let page: Int
    let width: Int
    let height: Int
    let label: String?
    /// From where the last citation began through this page.
    let through: String?
    let short: String
    let indicator: String
    let description: String

    init(_ page: PreviewWirePageReply) {
        citeLabel = page.citeLabel
        menu = page.menu
        reader = page.reader
        self.page = Int(page.page)
        width = Int(page.width)
        height = Int(page.height)
        label = page.label
        through = page.through
        short = page.short
        indicator = page.indicator
        description = page.description
    }

    var canvas: PreviewCanvasPage {
        PreviewCanvasPage(number: page, size: CGSize(width: CGFloat(width) / 1000, height: CGFloat(height) / 1000),
                          accessibilityLabel: indicator)
    }
}

struct PreviewPlace: Equatable, Sendable {
    let page: Int
    let y: Int

    var canvas: PreviewCanvasPoint {
        PreviewCanvasPoint(page: page, point: CGPoint(x: 0, y: CGFloat(y) / 1000))
    }

    init(page: Int, y: Int = 0) {
        self.page = page
        self.y = y
    }

    init(_ point: PreviewCanvasPoint) {
        self.init(page: point.page, y: Self.units(point.point.y))
    }

    init(_ place: PdfRenderPreviewPlace) {
        self.init(page: Int(place.page), y: Int(place.y))
    }

    static func units(_ points: CGFloat) -> Int { Int((points * 1000).rounded()) }
}

extension PdfRenderPreviewRect {
    var canvas: CGRect {
        CGRect(x: CGFloat(left) / 1000, y: CGFloat(top) / 1000,
               width: CGFloat(right - left) / 1000, height: CGFloat(bottom - top) / 1000)
    }
}

func previewError(_ error: Error) -> String {
    (error as? PreviewFailure)?.message ?? pickerError(error)
}

struct PreviewSelection {
    let id: UInt64
    let text: String
    let rectsByPage: [PreviewWireSelectionPage]
    var pages: String
}

typealias PreviewAction = PreviewWireAction

typealias PreviewEffect = PreviewWireEffect

struct PreviewFailure: Error {
    let message: String
    let noPdf: Bool
    let title: String
    let recovery: PreviewWireRecovery?
    let retry: Bool
}

struct PreviewClient: Sendable {
    typealias Shortcut = PreviewWireShortcut
    private let engine: EngineClient

    init(engine: EngineClient) { self.engine = engine }

    func request<M: PickerRPC>(
        _ method: M.Type, _ params: M.Parameters, opening: Bool = false, document: PreviewDocumentHandle? = nil
    ) async throws -> PreviewWireReply where M.Reply == PreviewWireReply {
        let (reply, _) = try await engine.previewRequest(method, params, opening: opening, document: document)
        return try Self.check(reply)
    }

    private static func check(_ reply: PreviewWireReply) throws -> PreviewWireReply {
        if case .failure(let message, let noPdf, let recovery, let retry, let title) = reply {
            throw PreviewFailure(message: message, noPdf: noPdf, title: title, recovery: recovery, retry: retry)
        }
        if case .cancelled = reply { throw CancellationError() }
        return reply
    }

    func open(_ request: PreviewOpenRequest) async throws -> PreviewDocumentInfo {
        let params = PreviewWireOpenRequest(handoff: request.handoff, libraryFile: request.libraryFile,
            peek: request.peek, printed: request.printed, target: request.target, words: request.words)
        let (reply, generation) = try await engine.previewRequest(PreviewOpenMethod.self, params,
            opening: request.peek == nil && request.handoff == nil, document: nil)
        guard case .open(let value) = try Self.check(reply), value.doc != 0
        else { throw PreviewClientError.invalidReply }
        guard value.pages <= UInt64(UInt32.max), value.anchor.place.page > 0,
              value.anchor.place.page <= value.pages, value.anchor.hit.map({ $0.place == value.anchor.place }) ?? true else {
            await close(PreviewDocumentHandle(id: value.doc, generation: generation))
            throw PreviewClientError.invalidReply
        }
        return PreviewDocumentInfo(value, generation: generation)
    }

    func words() async throws -> [String: String] {
        guard case .words(let words) = try await requestPreviewWords(PreviewWireCatalogueRequest(), opening: true)
        else { throw PreviewClientError.invalidReply }
        return Dictionary(words.map { ($0.id, $0.text) }, uniquingKeysWith: { first, _ in first })
    }

    func keys() async throws -> [Shortcut] {
        guard case .keys(let shortcuts) = try await requestPreviewKeys(PreviewWireCatalogueRequest(), opening: true)
        else { throw PreviewClientError.invalidReply }
        return shortcuts
    }

    func page(_ number: Int, in doc: PreviewDocumentHandle) async throws -> PreviewPageInfo {
        guard case .page(let value) = try await requestPreviewPage(PreviewWirePageRequest(doc: doc.id, page: UInt64(number)), document: doc)
        else { throw PreviewClientError.invalidReply }
        guard value.page == UInt64(number), value.width > 0, value.height > 0 else {
            throw PreviewClientError.invalidReply
        }
        return PreviewPageInfo(value)
    }

    /// What was marked where the reference is kept. Ibis only shows it.
    func highlights(_ doc: PreviewDocumentHandle) async throws -> [PreviewWireHighlight] {
        guard case .highlights(let value) = try await requestPreviewHighlights(PreviewWireDocRequest(doc: doc.id), document: doc)
        else { throw PreviewClientError.invalidReply }
        return value.highlights
    }

    func outline(_ doc: PreviewDocumentHandle) async throws -> PreviewWireOutline {
        guard case .outline(let value) = try await requestPreviewOutline(PreviewWireDocRequest(doc: doc.id), document: doc)
        else { throw PreviewClientError.invalidReply }
        return value
    }

    func tile(_ tile: PreviewCanvasTileRequest, in doc: PreviewDocumentHandle) async throws -> CGImage {
        let clip = PdfRenderPixelRect(height: UInt64(tile.height), width: UInt64(tile.width),
                                     x: UInt64(tile.x), y: UInt64(tile.y))
        let params = PreviewWireTileRequest(clip: clip, doc: doc.id, page: UInt64(tile.page),
                                           prefetch: tile.prefetch, scale: UInt64(tile.scale))
        guard case .tile(let value) = try await requestPreviewTile(params, document: doc)
        else { throw PreviewClientError.invalidReply }
        let path = value.path
        let lease = value.lease
        let image = await Task.detached {
            Result {
                guard value.width == UInt64(tile.width), value.height == UInt64(tile.height),
                      value.x == UInt64(tile.x), value.y == UInt64(tile.y) else {
                    throw PreviewClientError.invalidTile
                }
                return try Self.image(at: path, width: tile.width, height: tile.height)
            }
        }.value
        await release(lease, in: doc)
        try Task.checkCancellation()
        return try image.get()
    }

    func release(_ lease: UInt64, in doc: PreviewDocumentHandle) async {
        await engine.previewCleanup(PreviewReleaseMethod.self, PreviewWireReleaseRequest(doc: doc.id, lease: lease),
                                    document: doc)
    }

    private static func image(at path: String, width: Int, height: Int) throws -> CGImage {
        guard (1...PreviewCanvasTileRequest.side).contains(width), (1...PreviewCanvasTileRequest.side).contains(height) else { throw PreviewClientError.invalidTile }
        let bytes = try Data(contentsOf: URL(fileURLWithPath: path), options: .mappedIfSafe)
        guard bytes.count == width * height * 4,
              let provider = CGDataProvider(data: bytes as CFData),
              let image = CGImage(width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32,
                                  bytesPerRow: width * 4, space: CGColorSpaceCreateDeviceRGB(),
                                  bitmapInfo: [.byteOrder32Little, CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipFirst.rawValue)],
                                  provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
        else { throw PreviewClientError.invalidTile }
        return image
    }

    func pageText(_ page: Int, in doc: PreviewDocumentHandle) async throws -> PdfRenderPageText {
        guard case .text(let value) = try await requestPreviewText(PreviewWirePageRequest(doc: doc.id, page: UInt64(page)), document: doc)
        else { throw PreviewClientError.invalidReply }
        return value
    }

    func text(_ page: Int, in doc: PreviewDocumentHandle) async throws -> [PreviewCanvasLine] {
        let value = try await pageText(page, in: doc)
        let scalars = Array(value.text.unicodeScalars)
        return value.runs.compactMap { run in
            guard run.start < run.end, run.end <= scalars.count else { return nil }
            let value = String(String.UnicodeScalarView(scalars[Int(run.start)..<Int(run.end)]))
                .trimmingCharacters(in: .whitespacesAndNewlines)
            return value.isEmpty ? nil : PreviewCanvasLine(text: value, rect: run.rect.canvas)
        }
    }

    func find(_ query: String, from: UInt64, in doc: PreviewDocumentHandle) async throws -> PreviewWireHits {
        let params = PreviewWireFindRequest(doc: doc.id, from: from, query: query, recognize: nil)
        guard case .hits(let value) = try await requestPreviewFind(params, document: doc)
        else { throw PreviewClientError.invalidReply }
        return value
    }

    func goTo(_ printed: String, in doc: PreviewDocumentHandle) async throws -> PreviewWireGoTo {
        guard case .goTo(let value) = try await requestPreviewGoTo(PreviewWireGoToRequest(doc: doc.id, printed: printed), document: doc)
        else { throw PreviewClientError.invalidReply }
        return value
    }

    func select(_ drag: PreviewCanvasDrag, in doc: PreviewDocumentHandle) async throws -> PreviewSelection {
        func point(_ value: PreviewCanvasPoint) -> PreviewWirePoint {
            PreviewWirePoint(page: UInt64(value.page), x: Int64(PreviewPlace.units(value.point.x)),
                             y: Int64(PreviewPlace.units(value.point.y)))
        }
        let mode: PreviewWireSelectionMode = switch drag.mode {
        case .text: .text
        case .word: .word
        case .line: .line
        case .region: .region
        }
        let params = PreviewWireSelectRequest(doc: doc.id, from: point(drag.from), mode: mode, to: point(drag.to))
        switch try await requestPreviewSelect(params, document: doc) {
        case .selection(let value):
            return PreviewSelection(id: value.id, text: value.text, rectsByPage: value.rectsByPage, pages: value.pages)
        case .empty: throw PreviewClientError.emptySelection
        default: throw PreviewClientError.invalidReply
        }
    }

    func clearSelection(in doc: PreviewDocumentHandle) async throws {
        let params = PreviewWireActRequest(action: .clearSelection, doc: doc.id, original: nil, page: nil, pages: nil,
                                           preview: nil, printPages: nil, revision: nil, selection: nil)
        guard case .empty = try await requestPreviewAct(params, document: doc)
        else { throw PreviewClientError.invalidReply }
    }

    func act(_ action: PreviewAction, page: Int, field: PreviewWirePageField? = nil, selection: UInt64?,
             preview: Bool = false, revision: String? = nil, original: Fingerprint? = nil,
             in doc: PreviewDocumentHandle) async throws -> PreviewWireReply {
        let params = PreviewWireActRequest(action: action, doc: doc.id, original: original, page: UInt64(page), pages: field,
                                           preview: preview, printPages: nil, revision: revision, selection: selection)
        return try await requestPreviewAct(params, document: doc)
    }

    func remember(_ place: PreviewPlace, in doc: PreviewDocumentHandle) async throws {
        let params = PreviewWirePlaceRequest(doc: doc.id, page: UInt64(place.page), y: Int64(place.y))
        guard case .empty = try await requestPreviewPlace(params, document: doc)
        else { throw PreviewClientError.invalidReply }
    }

    func close(_ doc: PreviewDocumentHandle) async {
        await engine.previewCleanup(PreviewCloseMethod.self, PreviewWireDocRequest(doc: doc.id), document: doc)
    }
}

enum PreviewClientError: Error {
    case emptySelection
    case invalidReply
    case invalidTile
}
