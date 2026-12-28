import AppIntents
import CIbisNative
import Foundation

struct SearchReferencesIntent: AppIntent {
    static let title = LocalizedStringResource("intent-search-references", defaultValue: "Search References")
    static var parameterSummary: some ParameterSummary { Summary("Search references for \(\.$query)") }
    @Parameter(title: LocalizedStringResource("intent-search", defaultValue: "Search")) var query: String

    func perform() async throws -> some IntentResult & ReturnsValue<[ReferenceEntity]> {
        .result(value: try await ReferenceEntityQuery().entities(matching: query))
    }
}

struct CiteIntent: AppIntent {
    static let title = LocalizedStringResource("intent-cite", defaultValue: "Cite References")
    static var parameterSummary: some ParameterSummary { Summary("Cite \(\.$references) in \(\.$format)") }
    @Parameter(title: LocalizedStringResource("intent-references", defaultValue: "References")) var references: [ReferenceEntity]
    @Parameter(title: LocalizedStringResource("intent-format", defaultValue: "Format")) var format: FormatEntity?

    @MainActor
    func perform() async throws -> some IntentResult & ReturnsValue<String> {
        let result = try await MacSystemActions.running().citation(
            .cite(bibliography: false, format: format?.id, ids: references.map(\.id))
        )
        return .result(value: result.text)
    }
}

struct CiteRichTextIntent: AppIntent {
    static let title = LocalizedStringResource("intent-cite-rich-text", defaultValue: "Cite References as Rich Text")
    static var parameterSummary: some ParameterSummary { Summary("Cite \(\.$references) as rich text in \(\.$format)") }
    @Parameter(title: LocalizedStringResource("intent-references", defaultValue: "References")) var references: [ReferenceEntity]
    @Parameter(title: LocalizedStringResource("intent-format", defaultValue: "Format")) var format: FormatEntity?

    @MainActor
    func perform() async throws -> some IntentResult & ReturnsValue<AttributedString> {
        let result = try await MacSystemActions.running().citation(
            .cite(bibliography: false, format: format?.id, ids: references.map(\.id))
        )
        return .result(value: result.richText)
    }
}

struct BibliographyIntent: AppIntent {
    static let title = LocalizedStringResource("intent-bibliography", defaultValue: "Bibliography of References")
    static var parameterSummary: some ParameterSummary { Summary("Make a bibliography of \(\.$references) in \(\.$style)") }
    @Parameter(title: LocalizedStringResource("intent-references", defaultValue: "References")) var references: [ReferenceEntity]
    @Parameter(title: LocalizedStringResource("intent-style", defaultValue: "Style")) var style: BibliographyStyleEntity?

    @MainActor
    func perform() async throws -> some IntentResult & ReturnsValue<AttributedString> {
        let result = try await MacSystemActions.running().citation(
            .cite(bibliography: true, format: style?.id, ids: references.map(\.id))
        )
        return .result(value: result.richText)
    }
}

struct DocumentBibliographyIntent: AppIntent {
    static let title = LocalizedStringResource("intent-document-bibliography", defaultValue: "Bibliography of a Document")
    static var parameterSummary: some ParameterSummary { Summary("Make a bibliography of \(\.$document) in \(\.$style)") }
    @Parameter(title: LocalizedStringResource("intent-document", defaultValue: "Document")) var document: IntentFile
    @Parameter(title: LocalizedStringResource("intent-style", defaultValue: "Style")) var style: BibliographyStyleEntity?

    @MainActor
    func perform() async throws -> some IntentResult & ReturnsValue<AttributedString> {
        let system = try MacSystemActions.running()
        let result = try await withManuscript(document) { url in
            try await system.citation(.documentBibliography(path: url.path, style: style?.id))
        }
        return .result(value: result.richText)
    }
}

struct LookUpIdentifierIntent: AppIntent {
    static let title = LocalizedStringResource("intent-look-up", defaultValue: "Look Up a DOI, arXiv ID, or ISBN")
    static var parameterSummary: some ParameterSummary { Summary("Look up \(\.$identifier)") }
    @Parameter(title: LocalizedStringResource("intent-identifier", defaultValue: "Identifier")) var identifier: String

    @MainActor
    func perform() async throws -> some IntentResult & ReturnsValue<String> {
        .result(value: try await MacSystemActions.running().text(.lookup(identifier: identifier)))
    }
}

struct AddToLibraryIntent: AppIntent {
    static let title = LocalizedStringResource("intent-add-to-library", defaultValue: "Add to Library")
    static let description = IntentDescription(LocalizedStringResource("intent-add-to-library-about", defaultValue: "Review one BibTeX entry or identifier in Ibis before adding it."))
    static let supportedModes: IntentModes = .foreground(.immediate)
    static var parameterSummary: some ParameterSummary { Summary("Add \(\.$reference) to the library") }
    @Parameter(title: LocalizedStringResource("intent-entry-or-identifier", defaultValue: "BibTeX Entry or Identifier")) var reference: String

    @MainActor
    func perform() async throws -> some IntentResult {
        try MacSystemActions.running().present(.reviewReference(reference))
        return .result()
    }
}

struct CheckDocumentIntent: AppIntent {
    static let title = LocalizedStringResource("intent-check-document", defaultValue: "Check Document")
    static var parameterSummary: some ParameterSummary { Summary("Check citations in \(\.$document)") }
    @Parameter(title: LocalizedStringResource("intent-document", defaultValue: "Document")) var document: IntentFile

    @MainActor
    func perform() async throws -> some IntentResult & ReturnsValue<String> {
        let system = try MacSystemActions.running()
        let report = try await withManuscript(document) { try await system.shortcutCheckDocument($0) }
        return .result(value: ([report.message] + report.findings.map(\.text)).joined(separator: "\n"))
    }
}

struct CheckCitationsIntent: AppIntent {
    static let title = LocalizedStringResource("intent-check-citations", defaultValue: "Check Citations")
    static var parameterSummary: some ParameterSummary { Summary("Check citations in \(\.$text)") }
    @Parameter(title: LocalizedStringResource("intent-text", defaultValue: "Text")) var text: String

    @MainActor
    func perform() async throws -> some IntentResult & ReturnsValue<String> {
        .result(value: try await MacSystemActions.running().shortcutVerification(text).report)
    }
}

struct CopyMcpSetupIntent: AppIntent {
    static let title = LocalizedStringResource("intent-copy-mcp-setup", defaultValue: "Copy MCP Setup")
    static var parameterSummary: some ParameterSummary { Summary("Copy MCP setup for \(\.$app)") }
    @Parameter(title: LocalizedStringResource("intent-ai-app", defaultValue: "AI App")) var app: McpClientEntity

    @MainActor
    func perform() async throws -> some IntentResult & ReturnsValue<String> {
        let text = try await MacSystemActions.running().text(.mcpSetup(client: app.id))
        guard withUtf8(text, { ibis_native_copy_text($0) }) else { throw SystemActionError.unavailable }
        return .result(value: text)
    }
}
