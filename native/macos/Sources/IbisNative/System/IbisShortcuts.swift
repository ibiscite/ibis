import AppIntents
import IbisPickerAction

struct IbisAppIntents: AppIntentsPackage {
    static let includedPackages: [any AppIntentsPackage.Type] = [IbisPickerActionPackage.self]
}

struct IbisShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(intent: OpenPickerIntent(), phrases: ["Open the \(.applicationName) picker"],
                    shortTitle: "Open Ibis", systemImageName: "magnifyingglass")
        AppShortcut(intent: SearchReferencesIntent(), phrases: ["Search \(.applicationName) references"],
                    shortTitle: "Search References", systemImageName: "books.vertical")
        AppShortcut(intent: CiteIntent(), phrases: ["Cite references with \(.applicationName)"],
                    shortTitle: "Cite References", systemImageName: "quote.closing")
        AppShortcut(intent: CiteRichTextIntent(), phrases: ["Cite as rich text with \(.applicationName)"],
                    shortTitle: "Cite as Rich Text", systemImageName: "textformat")
        AppShortcut(intent: BibliographyIntent(), phrases: ["Make a bibliography with \(.applicationName)"],
                    shortTitle: "Bibliography of References", systemImageName: "list.bullet")
        AppShortcut(intent: DocumentBibliographyIntent(), phrases: ["Make a document bibliography with \(.applicationName)"],
                    shortTitle: "Bibliography of a Document", systemImageName: "list.bullet.rectangle")
        AppShortcut(intent: LookUpIdentifierIntent(), phrases: ["Look up an identifier with \(.applicationName)"],
                    shortTitle: "Look Up Identifier", systemImageName: "link")
        AppShortcut(intent: AddToLibraryIntent(), phrases: ["Add a reference to \(.applicationName)"],
                    shortTitle: "Add to Library", systemImageName: "plus")
        AppShortcut(intent: CheckDocumentIntent(), phrases: ["Check a document with \(.applicationName)"],
                    shortTitle: "Check Document", systemImageName: "doc.text.magnifyingglass")
        AppShortcut(intent: CopyMcpSetupIntent(), phrases: ["Copy \(.applicationName) MCP setup"],
                    shortTitle: "Copy MCP Setup", systemImageName: "doc.on.doc")
    }
}
