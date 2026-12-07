import AppIntents
import CIbisNative
import Foundation

struct SearchReferencesIntent: AppIntent {
    static let title: LocalizedStringResource = "Search References"
    static var parameterSummary: some ParameterSummary { Summary("Search references for \(\.$query)") }
    @Parameter(title: "Search") var query: String

    func perform() async throws -> some IntentResult & ReturnsValue<[ReferenceEntity]> {
        .result(value: try await ReferenceEntityQuery().entities(matching: query))
    }
}

struct CiteIntent: AppIntent {
    static let title: LocalizedStringResource = "Cite References"
    static var parameterSummary: some ParameterSummary { Summary("Cite \(\.$references) in \(\.$format)") }
    @Parameter(title: "References") var references: [ReferenceEntity]
    @Parameter(title: "Format") var format: FormatEntity?

    @MainActor
    func perform() async throws -> some IntentResult & ReturnsValue<String> {
        let result = try await MacSystemActions.running().citation(
            .cite(bibliography: false, format: format?.id, ids: references.map(\.id))
        )
        return .result(value: result.text)
    }
}

struct CiteRichTextIntent: AppIntent {
    static let title: LocalizedStringResource = "Cite References as Rich Text"
    static var parameterSummary: some ParameterSummary { Summary("Cite \(\.$references) as rich text in \(\.$format)") }
    @Parameter(title: "References") var references: [ReferenceEntity]
    @Parameter(title: "Format") var format: FormatEntity?

    @MainActor
    func perform() async throws -> some IntentResult & ReturnsValue<AttributedString> {
        let result = try await MacSystemActions.running().citation(
            .cite(bibliography: false, format: format?.id, ids: references.map(\.id))
        )
        return .result(value: result.richText)
    }
}

struct BibliographyIntent: AppIntent {
    static let title: LocalizedStringResource = "Bibliography of References"
    static var parameterSummary: some ParameterSummary { Summary("Make a bibliography of \(\.$references) in \(\.$style)") }
    @Parameter(title: "References") var references: [ReferenceEntity]
    @Parameter(title: "Style") var style: BibliographyStyleEntity?

    @MainActor
    func perform() async throws -> some IntentResult & ReturnsValue<AttributedString> {
        let result = try await MacSystemActions.running().citation(
            .cite(bibliography: true, format: style?.id, ids: references.map(\.id))
        )
        return .result(value: result.richText)
    }
}

struct DocumentBibliographyIntent: AppIntent {
    static let title: LocalizedStringResource = "Bibliography of a Document"
    static var parameterSummary: some ParameterSummary { Summary("Make a bibliography of \(\.$document) in \(\.$style)") }
    @Parameter(title: "Document") var document: IntentFile
    @Parameter(title: "Style") var style: BibliographyStyleEntity?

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
    static let title: LocalizedStringResource = "Look Up a DOI, arXiv ID, or ISBN"
    static var parameterSummary: some ParameterSummary { Summary("Look up \(\.$identifier)") }
    @Parameter(title: "Identifier") var identifier: String

    @MainActor
    func perform() async throws -> some IntentResult & ReturnsValue<String> {
        .result(value: try await MacSystemActions.running().text(.lookup(identifier: identifier)))
    }
}

struct AddToLibraryIntent: AppIntent {
    static let title: LocalizedStringResource = "Add to Library"
    static let description = IntentDescription("Review one BibTeX entry or identifier in Ibis before adding it.")
    static let supportedModes: IntentModes = .foreground(.immediate)
    static var parameterSummary: some ParameterSummary { Summary("Add \(\.$reference) to the library") }
    @Parameter(title: "BibTeX Entry or Identifier") var reference: String

    @MainActor
    func perform() async throws -> some IntentResult {
        try MacSystemActions.running().present(.reviewReference(reference))
        return .result()
    }
}

struct CheckDocumentIntent: AppIntent {
    static let title: LocalizedStringResource = "Check Document"
    static var parameterSummary: some ParameterSummary { Summary("Check citations in \(\.$document)") }
    @Parameter(title: "Document") var document: IntentFile

    @MainActor
    func perform() async throws -> some IntentResult & ReturnsValue<String> {
        let system = try MacSystemActions.running()
        let report = try await withManuscript(document) { try await system.checkDocument($0) }
        return .result(value: ([report.message] + report.findings.map(\.text)).joined(separator: "\n"))
    }
}

struct CheckCitationsIntent: AppIntent {
    static let title: LocalizedStringResource = "Check Citations"
    static var parameterSummary: some ParameterSummary { Summary("Check citations in \(\.$text)") }
    @Parameter(title: "Text") var text: String

    @MainActor
    func perform() async throws -> some IntentResult & ReturnsValue<String> {
        .result(value: try await MacSystemActions.running().verification(text).report)
    }
}

struct CopyMcpSetupIntent: AppIntent {
    static let title: LocalizedStringResource = "Copy MCP Setup"
    static var parameterSummary: some ParameterSummary { Summary("Copy MCP setup for \(\.$app)") }
    @Parameter(title: "AI App") var app: McpClientEntity

    @MainActor
    func perform() async throws -> some IntentResult & ReturnsValue<String> {
        let text = try await MacSystemActions.running().text(.mcpSetup(client: app.id))
        guard withUtf8(text, { ibis_native_copy_text($0) }) else { throw SystemActionError.unavailable }
        return .result(value: text)
    }
}
