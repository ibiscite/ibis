import AppIntents
import AppKit
import IbisPickerAction
import XCTest
@testable import IbisNative

final class SystemActionsTests: XCTestCase {
    @MainActor
    func testShortcutActionsUseTheSameInventedLibraryAndFormatCatalogue() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let previous = MacSystemActions.current
        var openings: [String] = []
        MacSystemActions.current = MacSystemActions(engine: fixture.client(), libraryFile: { fixture.library }, open: {
            switch $0 {
            case let .picker(query): openings.append(query ?? "")
            case let .reviewReference(entry): openings.append(entry)
            }
            return true
        })
        defer { MacSystemActions.current = previous }

        let search = SearchReferencesIntent()
        search.query = "lanterns"
        let found = try await search.perform()
        let reference = try XCTUnwrap(found.value?.first)
        XCTAssertEqual(reference.title, "Invented lanterns of North Quay")
        XCTAssertTrue(ReferenceSpotlight.isReferenceID(reference.id))
        let resolved = try await ReferenceEntityQuery().entities(for: [reference.id, "id:missing"])
        XCTAssertEqual(resolved.map(\.id), [reference.id])

        let format = try await FormatEntityQuery().entities(for: ["pandoc"]).first
        let cite = CiteIntent()
        cite.references = [reference]
        cite.format = try XCTUnwrap(format)
        let cited = try await cite.perform()
        XCTAssertEqual(cited.value, "[@vale2024lanterns]")

        let styles = try await BibliographyStyleQuery().entities(for: ["apa"])
        let style = try XCTUnwrap(styles.first)
        let bibliography = BibliographyIntent()
        bibliography.references = [reference]
        bibliography.style = style
        let entries = try await bibliography.perform()
        let rich = try XCTUnwrap(entries.value)
        XCTAssertTrue(String(rich.characters).contains("Journal of Imaginary Cities"))
        let attributed = NSAttributedString(rich)
        var italic = false
        attributed.enumerateAttribute(.font, in: NSRange(location: 0, length: attributed.length)) { value, _, _ in
            italic = italic || (value as? NSFont)?.fontDescriptor.symbolicTraits.contains(.italic) == true
        }
        XCTAssertTrue(italic)

        let manuscript = IntentFile(data: Data("[@vale2024lanterns]\n".utf8), filename: "Invented.md")
        let documentBibliography = DocumentBibliographyIntent()
        documentBibliography.document = manuscript
        documentBibliography.style = style
        let documentEntries = try await documentBibliography.perform()
        XCTAssertTrue(String(try XCTUnwrap(documentEntries.value).characters).contains("North Quay"))

        let check = CheckDocumentIntent()
        check.document = IntentFile(data: Data("[@inventedMissing]\n".utf8), filename: "Invented.md")
        let report = try await check.perform()
        XCTAssertTrue(try XCTUnwrap(report.value).contains("inventedMissing"))

        let picker = OpenPickerIntent()
        picker.query = "lanterns"
        _ = try await picker.perform()
        let add = AddToLibraryIntent()
        add.reference = "@book{invented,title={Invented Book}}"
        _ = try await add.perform()
        XCTAssertEqual(openings, ["lanterns", add.reference])
    }

    @MainActor
    func testOpeningForAddReferenceKeepsTheLookupUntilThePickerIsReady() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, useLibrary: { _ in }, defaults: TestDefaults())
        defer { panel.dismiss() }

        XCTAssertFalse(panel.pickerIsOpen)
        XCTAssertTrue(panel.beginLookup(.lookupText(text: "@book{invented,title={Invented Atlas}}")))
        try await eventually { store.settled && store.screen?.notice?.command == .enableOnlineLookup }
        XCTAssertTrue(store.run(.enableOnlineLookup))
        try await eventually { store.settled && store.screen?.addition?.citation.contains("Invented Atlas") == true }
    }

    @MainActor
    func testCitationVerificationUsesEngineReviewForCorrectedClipboardText() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let actions = MacSystemActions(engine: fixture.client(), libraryFile: { fixture.library }, open: { _ in false })
        let text = "A café uses [@vale2024lanterns].\nVale, M. (2020). Invented lanterns of North Quay."
        let model = CitationVerification(text: text, file: fixture.library.path, actions: actions)
        await model.load()
        let review = try XCTUnwrap(model.review)
        XCTAssertEqual(review.rows.map(\.status), [.inLibrary, .mismatch])
        XCTAssertEqual(review.copy.text, text)
        XCTAssertEqual(review.copy.count, 0)
        XCTAssertFalse(review.rows[1].fix.isEmpty)

        await model.fix(1)
        XCTAssertNil(model.problem)
        let updated = try XCTUnwrap(model.review)
        XCTAssertEqual(updated.rows.map(\.fixed), [false, true])
        XCTAssertEqual(updated.copy.count, 1)
        XCTAssertNotEqual(updated.copy.label, review.copy.label)
        XCTAssertEqual(updated.copy.text,
                       "A café uses [@vale2024lanterns].\nVale, M. (2024). Invented lanterns of North Quay.")
    }

    @MainActor
    func testSpotlightAttributeExposesOnlyAnOpaqueIDAndTitle() {
        let id = "id:" + String(repeating: "a", count: 64)
        let item = ReferenceSpotlight.item(.init(id: id, title: "Invented Book"))
        XCTAssertEqual(item.uniqueIdentifier, id)
        XCTAssertEqual(item.attributeSet.title, "Invented Book")
        XCTAssertNil(item.attributeSet.contentURL)
        XCTAssertNil(item.attributeSet.contentDescription)
        XCTAssertNil(item.attributeSet.authorNames)
    }

    @MainActor
    func testURLAndStatusDropInputs() throws {
        func query(_ text: String) throws -> String? { SystemPickerLink(try XCTUnwrap(URL(string: text)))?.query }
        XCTAssertEqual(try query("ibis://cite?q=Invented%20Book"), "Invented Book")
        for url in ["ibis://open?q=book", "ibis://cite?file=%2Finvented.bib", "ibis://cite?q=a&q=b",
                    "ibis://user@cite?q=a", "ibis://cite?q=hello%00world", "ibis://cite?q=%20"] {
            XCTAssertNil(try query(url), url)
        }
        let pdf = URL(fileURLWithPath: "/invented/Book.PDF")
        XCTAssertEqual(StatusItemDrop.Content.file(pdf), .pdf(pdf))
        let library = URL(fileURLWithPath: "/invented/Book.bib")
        XCTAssertEqual(StatusItemDrop.Content.file(library), .library(library))
        XCTAssertNil(StatusItemDrop.Content.file(URL(fileURLWithPath: "/invented/Book.md")))
    }
}
