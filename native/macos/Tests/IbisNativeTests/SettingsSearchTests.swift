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
        for page in SettingsDeclaration.pages {
            for row in page.groups.flatMap(\.rows) where row.isSupported {
                let found = SettingsMatch.search(SettingsDeclaration.text(row.label))
                XCTAssertTrue(found.contains { $0.row.id == row.id && $0.pane == page.id }, "\(row.id)")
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
        XCTAssertEqual(model.revealed, SettingsDeclaration.density.id)
        XCTAssertEqual(model.query, "")
    }

    func testRemembersThePaneInItsStore() {
        let engine = EngineClient(binary: URL(fileURLWithPath: "/usr/bin/false"))
        let defaults = TestDefaults()
        SettingsModel(engine: engine, defaults: defaults) { _, _ in }.choose(.libraries)
        XCTAssertEqual(SettingsModel(engine: engine, defaults: defaults) { _, _ in }.pane, .libraries)
    }
}
