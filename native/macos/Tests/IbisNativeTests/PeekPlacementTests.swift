import CoreGraphics
import XCTest
@testable import IbisNative

final class PeekPlacementTests: XCTestCase {
    private let size = CGSize(width: 336, height: 200)

    func testPeekKeepsItsSideAndTopAlignmentWhenItFits() {
        let visible = CGRect(x: 0, y: 0, width: 1600, height: 900)
        let picker = CGRect(x: 480, y: 320, width: 640, height: 360)
        XCTAssertEqual(PanelPlacement.beside(size: size, anchor: picker, within: visible, direction: .leftToRight),
                       CGRect(x: 1130, y: 480, width: 336, height: 200))
        XCTAssertEqual(PanelPlacement.beside(size: size, anchor: picker, within: visible, direction: .rightToLeft),
                       CGRect(x: 134, y: 480, width: 336, height: 200))
        let pickerAtRight = picker.offsetBy(dx: 200, dy: 0)
        XCTAssertEqual(PanelPlacement.beside(size: size, anchor: pickerAtRight, within: visible, direction: .leftToRight),
                       CGRect(x: 334, y: 480, width: 336, height: 200))
        let pickerAtLeft = picker.offsetBy(dx: -200, dy: 0)
        XCTAssertEqual(PanelPlacement.beside(size: size, anchor: pickerAtLeft, within: visible, direction: .rightToLeft),
                       CGRect(x: 930, y: 480, width: 336, height: 200))
    }

    func testPeekStaysVisibleAndClearOfThePickerWhenNeitherSideFits() {
        let visible = CGRect(x: 0, y: 0, width: 1280, height: 900)
        let picker = CGRect(x: 320, y: 320, width: 640, height: 400)
        let frame = PanelPlacement.beside(size: size, anchor: picker, within: visible, direction: .rightToLeft)

        XCTAssertTrue(visible.contains(frame), "Peek \(frame) extends beyond \(visible)")
        XCTAssertFalse(picker.intersects(frame), "There is room below the picker")
        XCTAssertEqual(frame.size, size)
    }

    func testPeekClampsVerticallyOnAnOffsetDisplay() {
        let visible = CGRect(x: -1280, y: 200, width: 1280, height: 800)
        let picker = CGRect(x: -760, y: 220, width: 640, height: 130)
        let frame = PanelPlacement.beside(size: size, anchor: picker, within: visible, direction: .leftToRight)

        XCTAssertTrue(visible.contains(frame), "Peek \(frame) extends beyond \(visible)")
        XCTAssertEqual(frame, CGRect(x: -1106, y: 200, width: 336, height: 200))
    }

    func testPeekStaysInsideTheDisplayWhenItCannotAvoidThePicker() {
        let visible = CGRect(x: -800, y: 200, width: 800, height: 600)
        let picker = CGRect(x: -740, y: 260, width: 690, height: 450)
        let frame = PanelPlacement.beside(size: size, anchor: picker, within: visible, direction: .leftToRight)

        XCTAssertTrue(visible.contains(frame), "Peek \(frame) extends beyond \(visible)")
        XCTAssertEqual(frame.size, size)
    }

    func testPeekUsesTheTrailingDisplayEdgeWhenNeitherSideHasMoreRoom() {
        let visible = CGRect(x: -800, y: 200, width: 800, height: 600)
        let picker = CGRect(x: -745, y: 260, width: 690, height: 450)
        XCTAssertEqual(PanelPlacement.beside(size: size, anchor: picker, within: visible, direction: .rightToLeft).minX,
                       visible.minX)
        XCTAssertEqual(PanelPlacement.beside(size: size, anchor: picker, within: visible, direction: .leftToRight).maxX,
                       visible.maxX)
    }

    func testAPaperToReadStandsInTheRoomBesideTheText() {
        let area = CGRect(x: 0, y: 40, width: 1700, height: 960), least = CGSize(width: 580, height: 400)
        let left = CGRect(x: 20, y: 100, width: 900, height: 800)
        XCTAssertEqual(PanelPlacement.reading(beside: left, line: nil, within: area, least: least),
                       CGRect(x: 930, y: 100, width: 770, height: 800))
        let right = CGRect(x: 780, y: 100, width: 900, height: 200)
        XCTAssertEqual(PanelPlacement.reading(beside: right, line: nil, within: area, least: least),
                       CGRect(x: 0, y: 40, width: 770, height: 400))
    }

    func testAPaperNeverCoversTheLineBeingWritten() {
        let area = CGRect(x: 0, y: 40, width: 1700, height: 960), least = CGSize(width: 580, height: 400)
        for x in stride(from: CGFloat(100), through: 1600, by: 50) {
            let line = CGRect(x: x, y: 500, width: 1, height: 20)
            let frame = PanelPlacement.reading(beside: area, line: line, within: area, least: least)
            XCTAssertFalse(frame.intersects(line), "\(x)")
            XCTAssertTrue(area.contains(frame))
        }
    }

    func testAWindowBelongsToTheDisplayWithMostOfIt() {
        let main = CGRect(x: 0, y: 0, width: 1440, height: 900)
        let other = CGRect(x: -1280, y: 200, width: 1280, height: 800)
        let window = CGRect(x: -760, y: 280, width: 960, height: 600)

        XCTAssertEqual(PanelPlacement.displayIndex(for: window, in: [main, other]), 1)
        XCTAssertNil(PanelPlacement.displayIndex(for: window.offsetBy(dx: -4000, dy: 0), in: [main, other]))
    }
}
