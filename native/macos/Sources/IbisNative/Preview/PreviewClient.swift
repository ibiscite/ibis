import AppKit

struct PreviewOpenRequest {
    typealias Target = PreviewWireTargetRequest

    let target: Target
    var printed: String? = nil
    var libraryFile: String? = nil
}

extension PreviewWireTargetRequest {
    static func item(_ item: ItemRef) -> Self { .item(attachment: nil, item: .id(value: item)) }
    static func file(_ url: URL) -> Self { .file(path: url.path) }
}

struct PreviewDocumentInfo {
    let doc: UInt64
    let identity: String
    let title: String
    let authors: String?
    let year: String?
    let reference: ItemRef?
    let pages: Int
    let first: PreviewPageInfo?
    let openAt: PreviewPlace
    let requestedMissing: String?
    let error: String?
    let recoveryUri: String?

    init(_ reply: PreviewWireReply) throws {
        guard let doc = reply.doc, let pages = reply.pages, let openAt = reply.openAt else {
            throw PreviewClientError.invalidReply
        }
        self.doc = doc
        identity = reply.identity ?? ""
        self.pages = Int(pages)
        self.openAt = PreviewPlace(openAt)
        title = reply.title ?? ""
        authors = reply.authors
        year = reply.year
        reference = reply.reference
        first = reply.first.map(PreviewPageInfo.init)
        requestedMissing = reply.requestedMissing
        error = reply.error
        recoveryUri = reply.recoveryUri
    }
}

struct PreviewPageInfo {
    let page: Int
    let width: Int
    let height: Int
    let label: String?
    let indicator: String
    let description: String

    init(_ page: PreviewWirePageReply) {
        self.page = Int(page.page)
        width = Int(page.width)
        height = Int(page.height)
        label = page.label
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

struct PreviewOutline {
    typealias Entry = PdfRenderBookmark
    let entries: [Entry]
    let inferred: Bool
}

struct PreviewMatches {
    typealias Hit = PreviewWireHit
    let hits: [Hit]
    let searchedPages: Int
    let done: Bool
}

struct PreviewSelection {
    let id: UInt64
    let text: String
    let rectsByPage: [PreviewWireSelectionPage]
}

typealias PreviewAction = PreviewWireAction

struct PreviewEffect {
    let kind: PreviewWireEffect
    let text: String?
    let html: String?
    let rtf: String?
    let path: String?
    let uri: String?
    let page: Int?

    init(_ reply: PreviewWireReply) throws {
        guard let kind = reply.kind else { throw PreviewClientError.invalidReply }
        self.kind = kind
        text = reply.text
        html = reply.html
        rtf = reply.rtf
        path = reply.path
        uri = reply.uri
        page = reply.page.map(Int.init)
    }
}

struct PreviewClient: Sendable {
    typealias Shortcut = PreviewWireShortcut
    private let engine: EngineClient

    init(engine: EngineClient) { self.engine = engine }

    private func request<M: PickerRPC>(_ method: M.Type, _ params: M.Parameters, opening: Bool = false)
        async throws -> PreviewWireReply where M.Reply == PreviewWireReply {
        var reply = try await engine.previewTurn(method, params, opening: opening)
        while let pending = reply.pending {
            let job = PreviewWireJobRequest(job: pending)
            do {
                try await Task.sleep(for: .milliseconds(20))
                reply = try await engine.previewTurn(PreviewPollMethod.self, job)
            } catch {
                _ = try? await engine.previewTurn(PreviewCancelMethod.self, job, cleanup: true)
                throw error
            }
        }
        return reply
    }

    func open(_ request: PreviewOpenRequest) async throws -> PreviewDocumentInfo {
        let params = PreviewWireOpenRequest(libraryFile: request.libraryFile, printed: request.printed, target: request.target)
        return try await PreviewDocumentInfo(self.request(PreviewOpenMethod.self, params, opening: true))
    }

    func words() async throws -> [String: String] {
        let reply = try await request(PreviewWordsMethod.self, PreviewWireCatalogueRequest(), opening: true)
        return Dictionary((reply.words ?? []).map { ($0.id, $0.text) }, uniquingKeysWith: { first, _ in first })
    }

    func shortcuts() async throws -> [Shortcut] {
        try await request(PreviewKeysMethod.self, PreviewWireCatalogueRequest(), opening: true).shortcuts ?? []
    }

    func page(_ number: Int, in doc: UInt64) async throws -> PreviewPageInfo {
        let reply = try await request(PreviewPageMethod.self, PreviewWirePageRequest(doc: doc, page: UInt64(number)))
        guard let page = reply.page, let width = reply.width, let height = reply.height,
              let rotation = reply.rotation, let indicator = reply.indicator, let description = reply.description
        else { throw PreviewClientError.invalidReply }
        return PreviewPageInfo(PreviewWirePageReply(description: description, height: height, indicator: indicator,
            label: reply.label, page: page, rotation: rotation, width: width))
    }

    func outline(_ doc: UInt64) async throws -> PreviewOutline {
        let reply = try await request(PreviewOutlineMethod.self, PreviewWireDocRequest(doc: doc))
        return PreviewOutline(entries: reply.entries ?? [], inferred: reply.inferred ?? false)
    }

    func tile(_ tile: PreviewCanvasTileRequest, in doc: UInt64) async throws -> CGImage {
        let clip = PdfRenderPixelRect(height: UInt64(tile.height), width: UInt64(tile.width),
                                     x: UInt64(tile.x), y: UInt64(tile.y))
        let params = PreviewWireTileRequest(clip: clip, doc: doc, page: UInt64(tile.page),
                                           prefetch: tile.prefetch, scale: UInt64(tile.scale))
        let reply = try await request(PreviewTileMethod.self, params)
        guard let path = reply.path, let lease = reply.lease else { throw PreviewClientError.invalidReply }
        let image = await Task.detached {
            Result {
                guard reply.width == Int64(tile.width), reply.height == Int64(tile.height) else {
                    throw PreviewClientError.invalidTile
                }
                return try Self.image(at: path, width: tile.width, height: tile.height)
            }
        }.value
        _ = try? await engine.previewTurn(PreviewReleaseMethod.self, PreviewWireReleaseRequest(doc: doc, lease: lease),
                                          cleanup: true)
        try Task.checkCancellation()
        return try image.get()
    }

    private static func image(at path: String, width: Int, height: Int) throws -> CGImage {
        guard (1...512).contains(width), (1...512).contains(height) else { throw PreviewClientError.invalidTile }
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

    func text(_ page: Int, in doc: UInt64) async throws -> [PreviewCanvasLine] {
        let reply = try await request(PreviewTextMethod.self, PreviewWirePageRequest(doc: doc, page: UInt64(page)))
        let scalars = Array((reply.text ?? "").unicodeScalars)
        return (reply.runs ?? []).compactMap { run in
            guard run.start < run.end, run.end <= scalars.count else { return nil }
            let value = String(String.UnicodeScalarView(scalars[Int(run.start)..<Int(run.end)]))
                .trimmingCharacters(in: .whitespacesAndNewlines)
            return value.isEmpty ? nil : PreviewCanvasLine(text: value, rect: run.rect.canvas)
        }
    }

    func find(_ query: String, from: Int, in doc: UInt64) async throws -> PreviewMatches {
        let params = PreviewWireFindRequest(doc: doc, from: UInt64(from), query: query)
        let reply = try await request(PreviewFindMethod.self, params)
        return PreviewMatches(hits: reply.hits ?? [], searchedPages: Int(reply.searchedPages ?? 0), done: reply.done ?? true)
    }

    func select(_ drag: PreviewCanvasDrag, in doc: UInt64) async throws -> PreviewSelection {
        func point(_ value: PreviewCanvasPoint) -> PreviewWirePoint {
            PreviewWirePoint(page: UInt64(value.page), x: Int64(PreviewPlace.units(value.point.x)),
                             y: Int64(PreviewPlace.units(value.point.y)))
        }
        let params = PreviewWireSelectRequest(doc: doc, from: point(drag.from),
            mode: drag.mode == .text ? .text : .region, to: point(drag.to))
        let reply = try await request(PreviewSelectMethod.self, params)
        guard let selection = reply.id else { throw PreviewClientError.invalidReply }
        return PreviewSelection(id: selection, text: reply.text ?? "", rectsByPage: reply.rectsByPage ?? [])
    }

    func act(_ action: PreviewAction, page: Int, fromPage: Int? = nil, selection: UInt64?, in doc: UInt64) async throws -> PreviewEffect {
        let params = PreviewWireActRequest(action: action, doc: doc, fromPage: fromPage.map(UInt64.init),
                                           page: UInt64(page), selection: selection)
        return try await PreviewEffect(request(PreviewActMethod.self, params))
    }

    func remember(_ place: PreviewPlace, printed: String? = nil, in doc: UInt64) async throws {
        let params = PreviewWirePlaceRequest(doc: doc, page: UInt64(place.page), printed: printed, y: Int64(place.y))
        _ = try await request(PreviewPlaceMethod.self, params)
    }

    func close(_ doc: UInt64) async {
        _ = try? await engine.previewTurn(PreviewCloseMethod.self, PreviewWireDocRequest(doc: doc), cleanup: true)
    }
}

private enum PreviewClientError: Error {
    case invalidReply
    case invalidTile
}
