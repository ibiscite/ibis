import AppKit
import UniformTypeIdentifiers
import Vision

enum ScreenText {
    @MainActor private static var copiedImageType: NSPasteboard.PasteboardType? {
        NSPasteboard.general.types?.first { UTType($0.rawValue)?.conforms(to: .image) == true }
    }

    // Advertised types are metadata. No pasteboard data is fetched until the fix runs.
    @MainActor static var hasCopiedImage: Bool { copiedImageType != nil }

    @MainActor static func readCopiedImage() async throws -> [String]? {
        // Read image bytes only. A copied file URL is not a copied screenshot.
        let image: CGImage? = autoreleasepool {
            let clipboard = NSPasteboard.general
            guard let type = copiedImageType, let data = clipboard.data(forType: type) else {
                return nil
            }
            return NSImage(data: data)?.cgImage(forProposedRect: nil, context: nil, hints: nil)
        }
        guard let image else { return nil }
        return try await read(image)
    }

    static func read(_ image: CGImage) async throws -> [String] {
        try Task.checkCancellation()
        let recognition = try Recognition()
        let worker = Task.detached(priority: .userInitiated) {
            try Task.checkCancellation()
            return try autoreleasepool { try recognition.read(image) }
        }
        return try await withTaskCancellationHandler {
            let lines = try await worker.value
            try Task.checkCancellation()
            return lines
        } onCancel: {
            worker.cancel()
            recognition.cancel()
        }
    }

    static func recognize(_ image: CGImage) throws -> [String] {
        try Recognition().read(image)
    }

    /// Configured before dispatch. The cancellation handler only calls Vision's cancel API.
    private final class Recognition: @unchecked Sendable {
        private let request = VNRecognizeTextRequest()

        init() throws {
            request.recognitionLevel = .accurate
            request.usesLanguageCorrection = true
            request.automaticallyDetectsLanguage = true
            let supported = try request.supportedRecognitionLanguages()
            let languages = Locale.preferredLanguages.compactMap { preferred in
                supported.first { $0 == preferred } ?? supported.first {
                    Locale(identifier: $0).language.languageCode == Locale(identifier: preferred).language.languageCode
                }
            }
            if !languages.isEmpty {
                request.recognitionLanguages = NSOrderedSet(array: languages).array.compactMap { $0 as? String }
            }
        }

        func cancel() { request.cancel() }

        func read(_ image: CGImage) throws -> [String] {
            try VNImageRequestHandler(cgImage: image, options: [:]).perform([request])
            return (request.results ?? []).sorted {
                let first = $0.boundingBox
                let second = $1.boundingBox
                return first.midY == second.midY ? first.minX < second.minX : first.midY > second.midY
            }.compactMap { $0.topCandidates(1).first?.string }
        }
    }
}
