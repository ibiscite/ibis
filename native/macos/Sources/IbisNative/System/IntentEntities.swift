import AppIntents
import Foundation

struct ReferenceEntity: AppEntity {
    static let typeDisplayRepresentation = TypeDisplayRepresentation(name: LocalizedStringResource("intent-reference", defaultValue: "Reference"))
    static let defaultQuery = ReferenceEntityQuery()

    let id: String
    @Property(title: LocalizedStringResource("intent-title", defaultValue: "Title")) var title: String
    @Property(title: LocalizedStringResource("intent-authors", defaultValue: "Authors")) var authors: [String]
    @Property(title: LocalizedStringResource("intent-year", defaultValue: "Year")) var year: String?

    init(_ reference: SystemReference) {
        id = reference.id
        title = reference.title
        authors = reference.authors
        year = reference.year
    }

    var displayRepresentation: DisplayRepresentation {
        let detail = (authors.first.map { [$0] } ?? []) + (year.map { [$0] } ?? [])
        return DisplayRepresentation(title: "\(title)", subtitle: detail.isEmpty ? nil : "\(detail.joined(separator: ", "))")
    }
}

struct ReferenceEntityQuery: EntityStringQuery {
    @MainActor
    func entities(for identifiers: [String]) async throws -> [ReferenceEntity] {
        try await MacSystemActions.running().references(.references(ids: identifiers)).map(ReferenceEntity.init)
    }

    @MainActor
    func entities(matching string: String) async throws -> [ReferenceEntity] {
        try await MacSystemActions.running().references(.search(query: string)).map(ReferenceEntity.init)
    }

    func suggestedEntities() async throws -> [ReferenceEntity] {
        try await entities(matching: "")
    }
}

struct FormatEntity: AppEntity {
    static let typeDisplayRepresentation = TypeDisplayRepresentation(name: LocalizedStringResource("intent-citation-format", defaultValue: "Citation Format"))
    static let defaultQuery = FormatEntityQuery()

    let id: String
    let name: String
    var displayRepresentation: DisplayRepresentation { DisplayRepresentation(title: "\(name)") }
}

struct FormatEntityQuery: EntityStringQuery {
    @MainActor
    func entities(for identifiers: [String]) async throws -> [FormatEntity] {
        let system = try MacSystemActions.running()
        return try await catalogued(identifiers) { try await system.formats($0, includeKeyFormats: true) }
            .map { FormatEntity(id: $0.id, name: $0.label) }
    }

    @MainActor
    func entities(matching string: String) async throws -> [FormatEntity] {
        try await MacSystemActions.running().formats(string, includeKeyFormats: true)
            .map { FormatEntity(id: $0.id, name: $0.label) }
    }

    func suggestedEntities() async throws -> [FormatEntity] {
        try await entities(matching: "")
    }
}

struct BibliographyStyleEntity: AppEntity {
    static let typeDisplayRepresentation = TypeDisplayRepresentation(name: LocalizedStringResource("intent-bibliography-style", defaultValue: "Bibliography Style"))
    static let defaultQuery = BibliographyStyleQuery()

    let id: String
    let name: String
    var displayRepresentation: DisplayRepresentation { DisplayRepresentation(title: "\(name)") }
}

struct BibliographyStyleQuery: EntityStringQuery {
    @MainActor
    func entities(for identifiers: [String]) async throws -> [BibliographyStyleEntity] {
        let system = try MacSystemActions.running()
        return try await catalogued(identifiers) { try await system.formats($0, includeKeyFormats: false) }
            .map { BibliographyStyleEntity(id: $0.id, name: $0.label) }
    }

    @MainActor
    func entities(matching string: String) async throws -> [BibliographyStyleEntity] {
        try await MacSystemActions.running().formats(string, includeKeyFormats: false)
            .map { BibliographyStyleEntity(id: $0.id, name: $0.label) }
    }

    func suggestedEntities() async throws -> [BibliographyStyleEntity] {
        try await entities(matching: "")
    }
}

@MainActor
private func catalogued(_ ids: [String], options: (String) async throws -> [SettingsCatalogueOption])
    async throws -> [SettingsCatalogueOption] {
    var result: [SettingsCatalogueOption] = []
    for id in ids {
        if let option = try await options(id).first(where: { $0.id == id }) { result.append(option) }
    }
    return result
}

struct McpClientEntity: AppEntity {
    static let typeDisplayRepresentation = TypeDisplayRepresentation(name: LocalizedStringResource("intent-ai-app", defaultValue: "AI App"))
    static let defaultQuery = McpClientQuery()

    let id: String
    let name: String
    var displayRepresentation: DisplayRepresentation { DisplayRepresentation(title: "\(name)") }
}

struct McpClientQuery: EntityQuery {
    func entities(for identifiers: [String]) async throws -> [McpClientEntity] {
        let available = try await suggestedEntities()
        return identifiers.compactMap { id in available.first(where: { $0.id == id }) }
    }

    @MainActor
    func suggestedEntities() async throws -> [McpClientEntity] {
        guard case let .mcpClients(clients) = try await MacSystemActions.running().call(.mcpClients) else {
            throw DaemonError.invalidFrame
        }
        return clients.map { McpClientEntity(id: $0.id, name: $0.label) }
    }
}
