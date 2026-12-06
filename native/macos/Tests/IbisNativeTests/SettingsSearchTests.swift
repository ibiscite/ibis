@testable import IbisNative
import XCTest

@MainActor
final class SettingsSearchTests: XCTestCase {
    func testLatestEngineSearchLeadsToItsSetting() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let model = SettingsModel(engine: fixture.client(), defaults: TestDefaults()) { _ in }
        model.query = "paste"
        model.query = SettingsDeclaration.text(SettingsDeclaration.density.label)
        try await eventually { !model.searching }
        XCTAssertEqual(model.matches.first?.id, SettingsDeclaration.density.id)
        model.revealHighlighted()
        XCTAssertEqual(model.pane, .appearance)
        XCTAssertEqual(model.revealed?.row, SettingsDeclaration.density.id)
        XCTAssertEqual(model.query, "")
    }

    func testArrowsChooseWhichRankedResultReturnOpens() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let model = SettingsModel(engine: fixture.client(), defaults: TestDefaults()) { _ in }
        model.query = "paste"
        try await eventually { !model.searching }
        let matches = model.matches
        guard matches.count > 1 else { return XCTFail("The query should find several settings") }
        XCTAssertEqual(model.highlighted, matches.first?.id)
        XCTAssertTrue(model.moveHighlight(1))
        model.revealHighlighted()
        XCTAssertEqual(model.revealed?.row, matches[1].id)
        XCTAssertEqual(model.pane, matches[1].pane)
        XCTAssertNil(model.highlighted)
    }

    func testRemembersThePaneInItsStore() {
        let engine = EngineClient(binary: URL(fileURLWithPath: "/usr/bin/false"))
        let defaults = TestDefaults()
        SettingsModel(engine: engine, defaults: defaults) { _ in }.choose(.libraries)
        XCTAssertEqual(SettingsModel(engine: engine, defaults: defaults) { _ in }.pane, .libraries)
    }
}
