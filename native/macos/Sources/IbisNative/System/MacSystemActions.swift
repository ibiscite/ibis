import AppKit
import CIbisNative
import IbisPickerAction

@MainActor
final class MacSystemActions {
    enum Opening {
        case picker(String?)
        case reviewReference(String)
    }

    static var current: MacSystemActions? {
        didSet {
            PickerIntentHost.open = current == nil ? nil : { try running().present(.picker($0)) }
        }
    }
    lazy var spotlight = ReferenceSpotlight()

    private let engine: EngineClient
    private let libraryFile: () -> URL?
    private let open: (Opening) -> Bool

    init(engine: EngineClient, libraryFile: @escaping () -> URL?, open: @escaping (Opening) -> Bool) {
        self.engine = engine
        self.libraryFile = libraryFile
        self.open = open
    }

    static func running() throws -> MacSystemActions {
        guard let current else { throw SystemActionError.unavailable }
        return current
    }

    func present(_ opening: Opening) throws {
        guard open(opening) else { throw SystemActionError.unavailable }
    }

    func call(_ action: SystemAction) async throws -> SystemActionResult {
        try await engine.requestSystemAction(.init(action: action, file: libraryFile()?.path, language: PickerWords.language))
    }

    func verification(_ text: String, file: String? = nil, localSelection: Bool = false) async throws -> CitationReview {
        let action: SystemAction = localSelection ? .checkCopiedCitation(text: text) : .verifyCitations(text: text)
        let result = try await engine.requestSystemAction(.init(action: action, file: file ?? libraryFile()?.path,
                                                               language: PickerWords.language))
        guard case let .citationReview(review) = result else { throw LinkError.invalidFrame }
        return review
    }

    /// The same check for Shortcuts, which has only the libraries Settings lets it use.
    func shortcutVerification(_ text: String) async throws -> CitationReview {
        guard case let .citationReview(review) = try await call(.shortcutVerifyCitations(text: text)) else {
            throw LinkError.invalidFrame
        }
        return review
    }

    func changeReference(_ request: SystemReferenceChange) async throws -> SystemReferenceChanged {
        try await engine.changeReference(request)
    }

    func references(_ action: SystemAction) async throws -> [SystemReference] {
        guard case let .references(references) = try await call(action) else { throw LinkError.invalidFrame }
        return references
    }

    func citation(_ action: SystemAction) async throws -> SystemCitation {
        guard case let .citation(citation) = try await call(action) else { throw LinkError.invalidFrame }
        return citation
    }

    func text(_ action: SystemAction) async throws -> String {
        guard case let .text(text) = try await call(action) else { throw LinkError.invalidFrame }
        return text
    }

    func formats(_ query: String, includeKeyFormats: Bool) async throws -> [SettingsCatalogueOption] {
        try await engine.citationFormats(matching: query, includingKeys: includeKeyFormats)
    }

    func shortcutCheckDocument(_ url: URL) async throws -> HomeReport {
        let connection = engine.separateConnection()
        let step = try await connection.runHome(
            .init(basis: nil, language: PickerWords.language, libraryFile: nil, work: .checkDocumentForShortcut(path: url.path))
        )
        guard case let .report(report) = step.result else { throw SystemActionError.message(step.status) }
        return report
    }

    func setSpotlight(_ library: LibraryId, enabled: Bool) async throws {
        _ = try await engine.requestSystemSpotlightChange(.init(enabled: enabled, library: library))
    }

    func setShortcuts(_ library: LibraryId, enabled: Bool) async throws {
        _ = try await engine.requestSystemShortcutsChange(.init(enabled: enabled, library: library))
    }
}

/// Shortcuts shows these words. It gives any other error only a number.
extension CustomLocalizedStringResourceConvertible where Self: LocalizedError {
    var localizedStringResource: LocalizedStringResource {
        "\(errorDescription ?? localizedDescription)"
    }
}

extension EngineClient.Rejected: CustomLocalizedStringResourceConvertible {}
extension LinkError: CustomLocalizedStringResourceConvertible {}

enum SystemActionError: LocalizedError, CustomLocalizedStringResourceConvertible {
    case unavailable
    case invalidFile
    case message(String)

    var errorDescription: String? {
        switch self {
        case .unavailable: PickerWords.text(.requestFailed)
        case .invalidFile: PickerWords.text(.unsupportedManuscript)
        case let .message(text): text
        }
    }
}

extension SystemCitation {
    @MainActor
    func copy(using token: UInt32) -> Bool {
        withUtf8(text) { text in
            withUtf8(html) { html in
                withUtf8(rtf) { rtf in
                    ibis_native_write(token, text, html, rtf, false, false) != 0
                }
            }
        }
    }

    @MainActor
    var richText: AttributedString {
        guard let rtf, let styled = try? NSAttributedString(data: Data(rtf.utf8),
            options: [.documentType: NSAttributedString.DocumentType.rtf], documentAttributes: nil),
              styled.string.trimmingCharacters(in: .whitespacesAndNewlines)
                == text.trimmingCharacters(in: .whitespacesAndNewlines),
              let rich = try? AttributedString(styled, including: \.appKit)
        else { return AttributedString(text) }
        return rich
    }
}
