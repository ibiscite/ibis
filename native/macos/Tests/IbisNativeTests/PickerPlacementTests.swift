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
        let defaults = MemoryPreferences()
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
        let field = CGRect(x: 180, y: 200, width: size.width, height: MacLayout.initialHeight)
        XCTAssertEqual(placement.remember(field, on: primary, size: field.size), field)

        let list = placement.open(on: primary, size: size, header: header)
        XCTAssertEqual(list.maxY, field.maxY)
        XCTAssertEqual(list.width, size.width)
        XCTAssertEqual(list.minY, primary.visible.minY)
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

    // An invented display left of and below the main one, with the Dock along its bottom.
    private let docked = PickerPlacement.Display(id: "docked",
        bounds: CGRect(x: 200, y: -300, width: 1400, height: 900),
        visible: CGRect(x: 200, y: -240, width: 1400, height: 815))

    func testCornersKeepTheMarginFromTheUsableEdges() {
        let visible = docked.visible
        let results = CGSize(width: 640, height: 432)
        XCTAssertEqual(PickerPlacement.frame(.topLeft, size: results, in: visible),
                       CGRect(x: 216, y: 127, width: 640, height: 432))
        XCTAssertEqual(PickerPlacement.frame(.topRight, size: results, in: visible),
                       CGRect(x: 944, y: 127, width: 640, height: 432))
        XCTAssertEqual(PickerPlacement.frame(.bottomLeft, size: results, in: visible),
                       CGRect(x: 216, y: -224, width: 640, height: 432))
        XCTAssertEqual(PickerPlacement.frame(.bottomRight, size: results, in: visible),
                       CGRect(x: 944, y: -224, width: 640, height: 432))
        XCTAssertEqual(PickerPlacement.frame(.centre, size: results, in: visible),
                       CGRect(x: 580, y: -48.5, width: 640, height: 432))

        // A tight frame shares what room there is; one too large fills the usable frame.
        let tight = CGRect(x: 200, y: -240, width: 660, height: 440)
        XCTAssertEqual(PickerPlacement.frame(.bottomRight, size: results, in: tight),
                       CGRect(x: 210, y: -236, width: 640, height: 432))
        XCTAssertEqual(PickerPlacement.frame(.topLeft, size: results, in: tight),
                       CGRect(x: 210, y: -236, width: 640, height: 432))
        XCTAssertEqual(PickerPlacement.frame(.topRight, size: CGSize(width: 800, height: 500), in: tight), tight)
    }

    private func writing(_ y: CGFloat, x: CGFloat = 700) -> PickerPlacement.Writing {
        .init(line: CGRect(x: x, y: y, width: 1, height: 20), window: CGRect(x: 300, y: -200, width: 900, height: 700))
    }

    func testItOpensUnderTheLineBeingWrittenAndNeverOverIt() throws {
        let inset = CGFloat(LayoutTokens.pickerInset), results = CGSize(width: 640, height: 432)
        let area = docked.visible.insetBy(dx: inset, dy: inset)
        for y in stride(from: docked.visible.minY, through: docked.visible.maxY - 20, by: 7) {
            let line = writing(y).line
            let frame = try XCTUnwrap(PickerPlacement.frame(beside: writing(y), size: results, in: docked.visible))
            XCTAssertFalse(frame.intersects(line), "\(y)")
            XCTAssertTrue(area.contains(frame), "\(y)")
            XCTAssertGreaterThanOrEqual(frame.height, 240)
            // Whole wherever a side holds it, and under the line wherever that side does.
            let below = line.minY - DesignTokens.gapRelated - area.minY
            if below >= results.height {
                XCTAssertEqual(frame.maxY, line.minY - DesignTokens.gapRelated)
                XCTAssertEqual(frame.height, results.height)
            } else if frame.minY > line.maxY, area.maxY - frame.minY >= results.height {
                XCTAssertEqual(frame.height, results.height)
            }
        }
    }

    func testItCentresOnTheDocumentYetStaysNearTheCaret() throws {
        let results = CGSize(width: 640, height: 432)
        func minX(_ x: CGFloat) throws -> CGFloat {
            try XCTUnwrap(PickerPlacement.frame(beside: writing(400, x: x), size: results, in: docked.visible)).minX
        }
        XCTAssertEqual(try minX(600), 430)
        XCTAssertEqual(try minX(900), 430)
        XCTAssertEqual(try minX(310), 294)
        XCTAssertLessThanOrEqual(1180, try minX(1180) + 640)
        // A line on another display says nothing about this one.
        XCTAssertNil(PickerPlacement.frame(beside: writing(2000), size: results, in: docked.visible))
    }

    func testAMoveBesideALineHoldsOnlyUntilThePickerCloses() {
        let inset = CGFloat(LayoutTokens.pickerInset), results = CGSize(width: 640, height: 432)
        var placement = PickerPlacement(defaults: MemoryPreferences())
        let home = placement.open(on: docked, size: results, header: header, inset: inset, writing: writing(400))
        let moved = home.offsetBy(dx: 120, dy: -90)
        XCTAssertEqual(placement.remember(moved, on: docked, size: results, inset: inset), moved)
        XCTAssertEqual(placement.fit(moved, size: results, inset: inset), moved)
        XCTAssertEqual(placement.open(on: docked, size: results, header: header, inset: inset, writing: writing(400)), home)
        // Without a line it opens where it always did.
        var fresh = PickerPlacement()
        XCTAssertEqual(placement.open(on: docked, size: results, header: header, inset: inset),
                       fresh.open(on: docked, size: results, header: header, inset: inset))
    }

    func testACornerKeepsItsMarginsAtEverySize() {
        let inset = CGFloat(LayoutTokens.pickerInset)
        let standard = CGSize(width: 640, height: 432)
        let large = CGSize(width: 760, height: 600)
        for corner in [OpeningPlacement.topLeft, .topRight, .bottomLeft, .bottomRight] {
            var placement = PickerPlacement()
            let opened = placement.open(on: docked, size: standard, header: header, inset: inset, placement: corner)
            XCTAssertEqual(opened, PickerPlacement.frame(corner, size: standard, in: docked.visible))
            XCTAssertEqual(placement.fit(opened, size: large, inset: inset),
                           PickerPlacement.frame(corner, size: large, in: docked.visible))
        }
    }

    func testARememberedMoveWinsUntilResetReturnsToTheChosenCorner() {
        let defaults = MemoryPreferences()
        var placement = PickerPlacement(defaults: defaults)
        let moved = CGRect(x: 500, y: 0, width: 640, height: 432)
        XCTAssertEqual(placement.remember(moved, on: docked, size: moved.size, inset: CGFloat(LayoutTokens.pickerInset)), moved)

        var reopened = PickerPlacement(defaults: defaults)
        XCTAssertEqual(reopened.open(on: docked, size: moved.size, header: header, inset: CGFloat(LayoutTokens.pickerInset),
                                     placement: .topRight), moved)

        reopened.reset(on: docked)
        XCTAssertEqual(reopened.open(on: docked, size: moved.size, header: header, restore: false,
                                     inset: CGFloat(LayoutTokens.pickerInset), placement: .topRight),
                       PickerPlacement.frame(.topRight, size: moved.size, in: docked.visible))
        XCTAssertEqual(reopened.open(on: docked, size: moved.size, header: header, inset: CGFloat(LayoutTokens.pickerInset),
                                     placement: .topRight),
                       PickerPlacement.frame(.topRight, size: moved.size, in: docked.visible))
    }

    func testACentredFallbackStaysCentredAsThePickerGrows() throws {
        let field = CGSize(width: 640, height: header)
        let results = CGSize(width: 640, height: 432)

        // A move remembered near the right of a display that has since shrunk no longer fits.
        var stale = PickerPlacement()
        let moved = CGRect(x: -700, y: 700, width: 640, height: header)
        XCTAssertEqual(stale.remember(moved, on: secondary, size: field, inset: CGFloat(LayoutTokens.pickerInset)), moved)
        let shrunk = PickerPlacement.Display(id: secondary.id,
            bounds: CGRect(x: -800, y: 100, width: 800, height: 600),
            visible: CGRect(x: -800, y: 100, width: 800, height: 570))
        let opened = stale.open(on: shrunk, size: field, header: header, inset: CGFloat(LayoutTokens.pickerInset),
                                placement: .topRight)
        XCTAssertEqual(opened.midX, shrunk.visible.midX)
        XCTAssertEqual(stale.fit(opened, size: results, inset: CGFloat(LayoutTokens.pickerInset))?.minX, opened.minX)

        // Unplugging a corner's display centres the open picker on the one left.
        var unplugged = PickerPlacement()
        _ = unplugged.open(on: secondary, size: field, header: header, inset: CGFloat(LayoutTokens.pickerInset),
                           placement: .bottomLeft)
        let centred = try XCTUnwrap(unplugged.screensChanged([primary], size: field, header: header,
                                                             inset: CGFloat(LayoutTokens.pickerInset)))
        XCTAssertEqual(centred.midX, primary.visible.midX)
        XCTAssertEqual(unplugged.fit(centred, size: results, inset: CGFloat(LayoutTokens.pickerInset))?.minX, centred.minX)
    }
}
