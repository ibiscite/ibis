import AppKit
import XCTest
@testable import IbisNative

@MainActor
final class PickerPlacementTests: XCTestCase {
    private let primary = PickerPlacement.Display(id: "primary",
        bounds: CGRect(x: 0, y: 0, width: 1400, height: 900),
        visible: CGRect(x: 0, y: 0, width: 1400, height: 870))
    private let secondary = PickerPlacement.Display(id: "secondary",
        bounds: CGRect(x: -1200, y: 100, width: 1200, height: 800),
        visible: CGRect(x: -1200, y: 100, width: 1200, height: 770))
    private let docked = PickerPlacement.Display(id: "docked",
        bounds: CGRect(x: 200, y: -300, width: 1400, height: 900),
        visible: CGRect(x: 200, y: -240, width: 1400, height: 815))

    private func writing(_ y: CGFloat) -> PickerPlacement.Writing {
        .init(line: CGRect(x: 700, y: y, width: 1, height: 20),
              window: CGRect(x: 300, y: -200, width: 900, height: 700))
    }

    func testTheEnginePlacesTheWindowOnEitherSideOfTheLine() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let client = fixture.client()
        var placement = PickerPlacement()
        for y: CGFloat in [400, 100, -200] {
            let text = writing(y)
            placement.open(on: docked, placement: .sentence, writing: text)
            let request = try XCTUnwrap(placement.request(size: .standard))
            XCTAssertEqual(request.sentence?.rect, text.line)
            XCTAssertEqual(request.document?.rect, text.window)
            let result = try await client.requestPickerPlace(request)
            let frame = result.frame.rect
            XCTAssertEqual(result.placement, .sentence)
            XCTAssertTrue(docked.visible.contains(frame))
            XCTAssertEqual(frame.midX, text.window?.midX)
            XCTAssertFalse(frame.intersects(text.line))
            if y == 400 {
                XCTAssertEqual(frame.maxY, text.line.minY - 8)
            } else {
                XCTAssertEqual(frame.minY, text.line.maxY + 8)
            }
        }
        placement.open(on: docked, placement: .bottomRight, writing: writing(400))
        let request = try XCTUnwrap(placement.request(size: .large))
        XCTAssertNil(request.sentence)
        XCTAssertNil(request.document)
        let corner = try await client.requestPickerPlace(request)
        XCTAssertEqual(corner.frame.rect, CGRect(x: 824, y: -224, width: 760, height: 600))
    }

    func testOpeningRestoresEachDisplaysDragAndSizeAcrossLaunches() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let client = fixture.client()
        let defaults = MemoryPreferences()
        var placement = PickerPlacement(defaults: defaults)
        let first = CGRect(x: 180, y: 350, width: 640, height: 300)
        let second = CGRect(x: -970, y: 290, width: 680, height: 350)
        for (display, frame) in [(primary, first), (secondary, second)] {
            placement.saveSize(frame.size, on: display)
            placement.remember(frame, on: display)
        }
        var reopened = PickerPlacement(defaults: defaults)
        for (display, frame) in [(primary, first), (secondary, second)] {
            reopened.open(on: display, placement: .topRight)
            let request = try XCTUnwrap(reopened.request(size: .standard))
            let result = try await client.requestPickerPlace(request)
            XCTAssertEqual(result.frame.rect, frame)
        }
        let moved = PickerPlacement.Display(id: secondary.id,
            bounds: secondary.bounds.offsetBy(dx: 2600, dy: -100),
            visible: secondary.visible.offsetBy(dx: 2600, dy: -100))
        reopened.screensChanged([primary, moved])
        let movedRequest = try XCTUnwrap(reopened.request(size: .standard))
        let movedResult = try await client.requestPickerPlace(movedRequest)
        XCTAssertEqual(movedResult.frame.rect, second.offsetBy(dx: 2600, dy: -100))
        reopened.screensChanged([primary])
        let unplugged = try XCTUnwrap(reopened.request(size: .standard))
        XCTAssertNil(unplugged.saved)
        XCTAssertEqual(unplugged.placement, .centre)
        reopened.reset(on: secondary)
        reopened.open(on: secondary, placement: .topRight)
        let reset = try XCTUnwrap(reopened.request(size: .standard))
        XCTAssertNil(reset.saved)
        XCTAssertNil(reset.width)
        XCTAssertNil(reset.height)
    }

    func testAMoveBesideALineHoldsOnlyUntilThePickerCloses() throws {
        var placement = PickerPlacement(defaults: MemoryPreferences())
        placement.open(on: docked, placement: .sentence, writing: writing(400))
        let home = try XCTUnwrap(placement.request(size: .standard))
        placement.remember(CGRect(x: 500, y: 0, width: 640, height: 432), on: docked)
        let moved = try XCTUnwrap(placement.request(size: .standard))
        XCTAssertNil(moved.sentence)
        XCTAssertNotNil(moved.saved)
        placement.open(on: docked, placement: .sentence, writing: writing(400))
        XCTAssertEqual(placement.request(size: .standard), home)
        placement.open(on: docked, placement: .centre)
        XCTAssertNil(placement.request(size: .standard)?.saved)
    }
}
