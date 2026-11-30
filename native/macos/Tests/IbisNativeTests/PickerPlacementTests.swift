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
    private let size = CGSize(width: 640, height: 300)
    private let header: CGFloat = 56

    func testOpeningRestoresEachDisplaysDragAcrossLaunches() throws {
        let suite = "PickerPlacementTests.\(UUID())"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        var placement = PickerPlacement(defaults: defaults)
        let first = CGRect(origin: CGPoint(x: 180, y: 350), size: size)
        let second = CGRect(origin: CGPoint(x: -970, y: 290), size: size)
        XCTAssertEqual(placement.remember(first, on: primary, size: size), first)
        XCTAssertEqual(placement.remember(second, on: secondary, size: size), second)

        var reopened = PickerPlacement(defaults: defaults)
        XCTAssertEqual(reopened.open(on: primary, size: size, header: header), first)
        XCTAssertEqual(reopened.open(on: secondary, size: size, header: header), second)

        reopened.reset(on: secondary)
        var defaultsOnly = PickerPlacement()
        XCTAssertEqual(reopened.open(on: secondary, size: size, header: header),
                       defaultsOnly.open(on: secondary, size: size, header: header))
        XCTAssertEqual(reopened.open(on: primary, size: size, header: header), first)
    }

    func testMovingADisplayPreservesItsPositionAndAnInvalidFrameCenters() {
        var placement = PickerPlacement()
        let dragged = CGRect(origin: CGPoint(x: -960, y: 190), size: size)
        XCTAssertEqual(placement.remember(dragged, on: secondary, size: size), dragged)
        let moved = PickerPlacement.Display(id: secondary.id,
            bounds: secondary.bounds.offsetBy(dx: 2600, dy: -100),
            visible: secondary.visible.offsetBy(dx: 2600, dy: -100))
        XCTAssertEqual(placement.screensChanged([primary, moved], size: size, header: header),
                       dragged.offsetBy(dx: 2600, dy: -100))

        let smaller = PickerPlacement.Display(id: moved.id,
            bounds: CGRect(x: 1400, y: 0, width: 840, height: 620),
            visible: CGRect(x: 1400, y: 0, width: 840, height: 590))
        let centered = CGRect(origin: CGPoint(x: smaller.visible.midX - size.width / 2,
                                              y: smaller.visible.midY - size.height / 2), size: size)
        XCTAssertEqual(placement.screensChanged([primary, smaller], size: size, header: header), centered)
        XCTAssertEqual(placement.open(on: smaller, size: size, header: header), centered)
    }

    func testSavedSearchFieldRestoresWithAListAndReturnsWhenItShrinks() {
        var placement = PickerPlacement()
        let field = CGRect(x: 180, y: 200, width: size.width, height: header)
        XCTAssertEqual(placement.remember(field, on: primary, size: field.size), field)

        let list = placement.open(on: primary, size: size, header: header)
        XCTAssertEqual(list, CGRect(origin: CGPoint(x: field.minX, y: primary.visible.minY), size: size))
        XCTAssertEqual(placement.fit(list, size: field.size), field)
    }

    func testSavedListRestoresWithOnlyTheSearchField() {
        var placement = PickerPlacement()
        let list = CGRect(origin: CGPoint(x: -960, y: secondary.visible.minY), size: size)
        XCTAssertEqual(placement.remember(list, on: secondary, size: size), list)

        let fieldSize = CGSize(width: size.width, height: header)
        let field = placement.open(on: secondary, size: fieldSize, header: header)
        XCTAssertEqual(field, CGRect(x: list.minX, y: list.maxY - header, width: size.width, height: header))
        XCTAssertEqual(placement.fit(field, size: size), list)
    }

    func testUnpluggingADisplayCentersTheOpenPickerOnTheRemainingDisplay() {
        var placement = PickerPlacement()
        let first = CGRect(origin: CGPoint(x: 180, y: 350), size: size)
        XCTAssertEqual(placement.remember(first, on: primary, size: size), first)
        _ = placement.open(on: secondary, size: size, header: header)

        let centered = CGRect(origin: CGPoint(x: primary.visible.midX - size.width / 2,
                                              y: primary.visible.midY - size.height / 2), size: size)
        XCTAssertEqual(placement.screensChanged([primary], size: size, header: header), centered)
        XCTAssertEqual(placement.display, primary)
        XCTAssertEqual(placement.fit(centered, size: CGSize(width: 640, height: 720))?.minY, primary.visible.minY)
        XCTAssertEqual(placement.open(on: primary, size: size, header: header), first)
    }
}
