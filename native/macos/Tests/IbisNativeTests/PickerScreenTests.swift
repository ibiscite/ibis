import AppKit
import XCTest
@testable import IbisNative

@MainActor
final class PickerScreenTests: XCTestCase {
    func testFormatMenuUsesItsOwnSearchAndUndoRestoresTheOriginal() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let opened = try await engine.openWhenRead(fixture.opening)
        let first = try await engine.find("lanterns", in: opened.revision)
        try await engine.press(XCTUnwrap(first.formatButton), in: first)
        let menu = try await engine.draw(in: opened.revision, after: first.number)
        XCTAssertFalse(menu.buttons.contains { $0.id == "cite" })
        let other = try XCTUnwrap(menu.buttons.first { $0.id.hasPrefix("style-") && $0.checked == false })
        try await engine.pickerInput(PickerPressMethod.self, .init(clipboardGuard: nil, opening: opened.revision,
            scene: menu.number, what: .filter(text: other.label)))
        let filtered = try await engine.draw(in: opened.revision, after: menu.number) {
            $0.buttons.contains { $0.id == other.id } && $0.buttons.count < menu.buttons.count
        }
        XCTAssertNil(filtered.field.set)
        try await engine.press(other.id, in: filtered)
        let changed = try await engine.draw(in: opened.revision, after: filtered.number) {
            $0.panel == nil && $0.main != nil
        }
        XCTAssertNotEqual(changed.format, first.format)
        try await engine.press("undo", in: changed)
        let undone = try await engine.draw(in: opened.revision, after: changed.number) { $0.format == first.format }
        XCTAssertEqual(undone.citation?.references.first?.item, first.citation?.references.first?.item)
    }

    func testAnOldPressCannotCopyANewerSearch() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let opened = try await engine.openWhenRead(fixture.opening)
        let first = try await engine.find("lanterns", in: opened.revision)
        XCTAssertNotNil(first.main)
        let miss = try await engine.find("nonexistentwork", in: opened.revision, number: 2)
        XCTAssertNil(miss.main)
        try await engine.press("copy", in: first)
        let still = try await engine.draw(in: opened.revision, after: miss.number)
        XCTAssertNil(still.citation)
        XCTAssertNil(still.field.set)
        let found = try await engine.find("lanterns", in: opened.revision, number: 3)
        try await engine.confirmCopy(in: found)
        let sent = try await engine.draw(in: opened.revision, after: found.number) { $0.field.set?.after == 3 }
        XCTAssertNil(sent.citation)
    }

    func testCommandsAndPaperLeaveTheSearchAlone() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let opened = try await engine.openWhenRead(fixture.opening)
        let first = try await engine.find("lanterns", in: opened.revision)
        try await engine.press("cmd-Actions", in: first)
        let actions = try await engine.draw(in: opened.revision, after: first.number)
        try await engine.press("cmd-Peek", in: actions)
        let details = try await engine.draw(in: opened.revision, after: actions.number)
        guard case let .paper(_, close, item, paper) = details.panel else { return XCTFail("Expected a paper") }
        XCTAssertEqual(item, first.citation?.references.first?.item)
        XCTAssertTrue(paper.heading.contains("lanterns"))
        try await engine.press(close, in: details)
        let back = try await engine.draw(in: opened.revision, after: details.number)
        XCTAssertEqual(first.citation, back.citation)
        XCTAssertNil(back.field.set)
    }

    func testCitationDetailsStayWithTheReferenceOnTheShelf() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let opened = try await engine.openWhenRead(fixture.opening)
        let first = try await engine.find("lanterns, p. 12", in: opened.revision)
        try await engine.press("details", in: first, on: .reference(reference: 0))
        let details = try await engine.draw(in: opened.revision, after: first.number)
        guard case let .details(close, _, _, locators, index, order) = details.panel else { return XCTFail("Expected Details") }
        XCTAssertTrue(locators.contains { $0.term == .page })
        XCTAssertTrue(order.contains(.locatorValue))
        let reference = try XCTUnwrap(details.citation?.references.first)
        XCTAssertEqual(reference.details.locator?.value, "12")
        let value = PickerDetails(form: nil, locator: Locator(term: .page, value: "17"), prefix: nil, suffix: nil)
        try await engine.pickerInput(PickerPressMethod.self, .init(clipboardGuard: nil, opening: opened.revision,
            scene: details.number, what: .details(control: .locatorValue, details: value, locatorKind: .page, reference: index)))
        let edited = try await engine.draw(in: opened.revision, after: details.number) {
            $0.citation?.references.first?.details.locator?.value == "17"
        }
        try await engine.press(close, in: edited)
        let shelf = try await engine.draw(in: opened.revision, after: edited.number) { $0.panel == nil && $0.main != nil }
        // Adding a typed match gives it a new occurrence ID on the shelf.
        let added = try XCTUnwrap(shelf.citation?.references.first)
        XCTAssertEqual(shelf.citation?.references.count, 1)
        XCTAssertTrue(added.added)
        XCTAssertEqual(added.item, reference.item)
        XCTAssertEqual(added.details.locator?.value, "17")
    }
}
