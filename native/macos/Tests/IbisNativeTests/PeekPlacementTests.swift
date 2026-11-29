import CoreGraphics
import XCTest
@testable import IbisNative

final class PeekPlacementTests: XCTestCase {
    private let size = CGSize(width: 336, height: 200)

    func testPeekKeepsItsSideAndTopAlignmentWhenItFits() {
        let visible = CGRect(x: 0, y: 0, width: 1600, height: 900)
        let picker = CGRect(x: 480, y: 320, width: 640, height: 360)
        XCTAssertEqual(PeekPanel.placement(size: size, beside: picker, within: visible, direction: .leftToRight),
                       CGRect(x: 1130, y: 480, width: 336, height: 200))
        XCTAssertEqual(PeekPanel.placement(size: size, beside: picker, within: visible, direction: .rightToLeft),
                       CGRect(x: 134, y: 480, width: 336, height: 200))
        let pickerAtRight = picker.offsetBy(dx: 200, dy: 0)
        XCTAssertEqual(PeekPanel.placement(size: size, beside: pickerAtRight, within: visible, direction: .leftToRight),
                       CGRect(x: 334, y: 480, width: 336, height: 200))
        let pickerAtLeft = picker.offsetBy(dx: -200, dy: 0)
        XCTAssertEqual(PeekPanel.placement(size: size, beside: pickerAtLeft, within: visible, direction: .rightToLeft),
                       CGRect(x: 930, y: 480, width: 336, height: 200))
    }

    func testPeekStaysVisibleAndClearOfThePickerWhenNeitherSideFits() {
        let visible = CGRect(x: 0, y: 0, width: 1280, height: 900)
        let picker = CGRect(x: 320, y: 320, width: 640, height: 400)
        let frame = PeekPanel.placement(size: size, beside: picker, within: visible, direction: .rightToLeft)

        XCTAssertTrue(visible.contains(frame), "Peek \(frame) extends beyond \(visible)")
        XCTAssertFalse(picker.intersects(frame), "There is room below the picker")
        XCTAssertEqual(frame.size, size)
    }

    func testPeekClampsVerticallyOnAnOffsetDisplay() {
        let visible = CGRect(x: -1280, y: 200, width: 1280, height: 800)
        let picker = CGRect(x: -760, y: 220, width: 640, height: 130)
        let frame = PeekPanel.placement(size: size, beside: picker, within: visible, direction: .leftToRight)

        XCTAssertTrue(visible.contains(frame), "Peek \(frame) extends beyond \(visible)")
        XCTAssertEqual(frame, CGRect(x: -1106, y: 200, width: 336, height: 200))
    }

    func testPeekStaysInsideTheDisplayWhenItCannotAvoidThePicker() {
        let visible = CGRect(x: -800, y: 200, width: 800, height: 600)
        let picker = CGRect(x: -740, y: 260, width: 690, height: 450)
        let frame = PeekPanel.placement(size: size, beside: picker, within: visible, direction: .leftToRight)

        XCTAssertTrue(visible.contains(frame), "Peek \(frame) extends beyond \(visible)")
        XCTAssertEqual(frame.size, size)
    }

    func testPeekUsesTheTrailingDisplayEdgeWhenNeitherSideHasMoreRoom() {
        let visible = CGRect(x: -800, y: 200, width: 800, height: 600)
        let picker = CGRect(x: -745, y: 260, width: 690, height: 450)
        XCTAssertEqual(PeekPanel.placement(size: size, beside: picker, within: visible, direction: .rightToLeft).minX,
                       visible.minX)
        XCTAssertEqual(PeekPanel.placement(size: size, beside: picker, within: visible, direction: .leftToRight).maxX,
                       visible.maxX)
    }
}
