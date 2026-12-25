import CoreGraphics
import XCTest
@testable import IbisOCR

final class ReadingOrderTests: XCTestCase {
    func testColumnsStayTogetherBelowAHeading() {
        let boxes = [
            CGRect(x: 0.55, y: 0.7, width: 0.4, height: 0.04),
            CGRect(x: 0.05, y: 0.7, width: 0.4, height: 0.04),
            CGRect(x: 0.05, y: 0.9, width: 0.9, height: 0.04),
            CGRect(x: 0.05, y: 0.6, width: 0.3, height: 0.04),
            CGRect(x: 0.55, y: 0.6, width: 0.4, height: 0.04),
        ]
        XCTAssertEqual(readingOrder(boxes), [2, 1, 3, 0, 4])
        XCTAssertEqual(readingOrder([boxes[3], boxes[2], boxes[1]]), [1, 2, 0])
    }
}
