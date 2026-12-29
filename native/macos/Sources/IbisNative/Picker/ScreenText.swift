import AppKit
import ImageIO
import UniformTypeIdentifiers
import Vision

enum ScreenText {
    @MainActor private static var copiedImageType: NSPasteboard.PasteboardType? {
        NSPasteboard.general.types?.first { UTType($0.rawValue)?.conforms(to: .image) == true }
    }

    @MainActor static func capture() async throws -> [String]? {
        if ScreenSnip.canCapture {
            guard let image = try await ScreenSnip().capture() else { return nil }
            return try await read(image)
        }
        ScreenSnip.requestAccessOnce()
        let board = NSPasteboard.general
        let count = board.changeCount
        let type = copiedImageType
        let alert = NSAlert()
        alert.messageText = PickerWords.text(.settingsScreenAccess)
        alert.informativeText = PickerWords.text(.settingsScreenAccessLine)
        alert.addButton(withTitle: PickerWords.text(.allowScreenRecording))
        alert.addButton(withTitle: PickerWords.text(.cancel))
        if type != nil { alert.addButton(withTitle: PickerWords.text(.useCopiedScreenshot)) }
        switch alert.runModal() {
        case .alertFirstButtonReturn:
            if !NSWorkspace.shared.open(URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")!) {
                throw CocoaError(.fileReadUnknown)
            }
            return nil
        case .alertThirdButtonReturn: break
        default: return nil
        }
        // Read image bytes only. A copied file URL is not a copied screenshot.
        let image: CGImage? = autoreleasepool {
            guard let type, board.changeCount == count, let data = board.data(forType: type),
                  board.changeCount == count else {
                return nil
            }
            return NSImage(data: data)?.cgImage(forProposedRect: nil, context: nil, hints: nil)
        }
        guard let image else { throw CocoaError(.fileReadCorruptFile) }
        return try await read(image)
    }

    static func loadPhoto(_ url: URL) async throws -> CGImage {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        guard url.isFileURL, let size = try url.resourceValues(forKeys: [.fileSizeKey]).fileSize,
              size > 0, size <= 64 * 1024 * 1024,
              let source = CGImageSourceCreateWithURL(url as CFURL, nil),
              let image = CGImageSourceCreateThumbnailAtIndex(source, 0, [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceCreateThumbnailWithTransform: true,
                kCGImageSourceThumbnailMaxPixelSize: 4096
              ] as CFDictionary) else { throw CocoaError(.fileReadCorruptFile) }
        return image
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
