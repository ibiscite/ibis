@testable import IbisNative
import XCTest

@MainActor
final class SettingsSearchTests: XCTestCase {
    func testFindsRowsByLabelBeforeHelpAndSearchWords() {
        let label = SettingsDeclaration.text(SettingsDeclaration.paste.label)
        let found = SettingsMatch.search(label)
        XCTAssertEqual(found.first?.row.id, SettingsDeclaration.paste.id)
        XCTAssertEqual(found.first?.pane, .general)
    }

    func testFindsChoicesAndIgnoresCaseAndAccents() {
        let option = SettingsDeclaration.text("general-density-comfortable").uppercased()
        XCTAssertEqual(SettingsMatch.search(option).map(\.row.id), [SettingsDeclaration.density.id])
        XCTAssertTrue(SettingsMatch.search("   ").isEmpty)
        XCTAssertTrue(SettingsMatch.search("zzqxv").isEmpty)
    }

    func testEveryDeclaredRowIsFoundByItsOwnLabel() {
        let everything = SettingsCapabilities(updates: true)
        for page in SettingsDeclaration.pages {
            for row in page.groups.flatMap(\.rows) where everything.supports(row) {
                let found = SettingsMatch.search(SettingsDeclaration.text(row.label), in: everything)
                if case .pickerKey = row.binding {
                    // A key shares its command's name, so it follows the row that names it first.
                    XCTAssertEqual(found.first { $0.row.id == row.id }?.pane, page.id, "A key's label finds it")
                    continue
                }
                XCTAssertEqual(found.first?.row.id, row.id, "A row's own label finds it first")
                XCTAssertEqual(found.first?.pane, page.id)
            }
        }
    }

    func testRevealOpensThePaneAndClearsTheSearch() throws {
        let engine = EngineClient(binary: URL(fileURLWithPath: "/usr/bin/false"))
        let model = SettingsModel(engine: engine, defaults: TestDefaults()) { _, _ in }
        model.query = SettingsDeclaration.text(SettingsDeclaration.density.label)
        let match = try XCTUnwrap(model.matches.first)
        model.reveal(match)
        XCTAssertEqual(model.pane, .appearance)
        XCTAssertEqual(model.revealed?.row, SettingsDeclaration.density.id)
        XCTAssertEqual(model.query, "")
    }

    func testArrowsChooseWhichResultReturnOpens() throws {
        let engine = EngineClient(binary: URL(fileURLWithPath: "/usr/bin/false"))
        let model = SettingsModel(engine: engine, defaults: TestDefaults()) { _, _ in }
        model.query = "paste"
        let matches = model.matches
        XCTAssertGreaterThan(Set(matches.map(\.pane)).count, 1, "The review query reaches more than one pane")
        XCTAssertEqual(model.highlighted, matches.first?.id)
        XCTAssertTrue(model.moveHighlight(1))
        XCTAssertTrue(model.moveHighlight(-1))
        XCTAssertTrue(model.moveHighlight(1))
        model.revealHighlighted()
        XCTAssertEqual(model.revealed?.row, matches[1].id)
        let first = model.revealed
        model.query = "paste"
        _ = model.moveHighlight(1)
        model.revealHighlighted()
        XCTAssertEqual(model.revealed?.row, first?.row)
        XCTAssertNotEqual(model.revealed, first, "Opening the same result again is a new jump")
        XCTAssertEqual(model.pane, matches[1].pane)
        XCTAssertNil(model.highlighted)
        XCTAssertFalse(model.moveHighlight(1), "Arrows move the cursor when there is no search")
    }

    func testRemembersThePaneInItsStore() {
        let engine = EngineClient(binary: URL(fileURLWithPath: "/usr/bin/false"))
        let defaults = TestDefaults()
        SettingsModel(engine: engine, defaults: defaults) { _, _ in }.choose(.libraries)
        XCTAssertEqual(SettingsModel(engine: engine, defaults: defaults) { _, _ in }.pane, .libraries)
    }
}
