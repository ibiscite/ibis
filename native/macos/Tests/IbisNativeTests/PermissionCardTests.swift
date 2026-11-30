import AppKit
import CoreText
import Foundation
import XCTest
@testable import IbisNative

final class PermissionCardTests: XCTestCase {
    @MainActor
    func testTheChooserAndFinderLeadToTheSameInstalledCopy() {
        let app = URL(fileURLWithPath: "/invented/Tools & Références/Renamed Ibis Nightly.app", isDirectory: true)
        var shown: URL?
        let card = PermissionCard(appURL: app, reveal: { shown = $0 }, close: {})

        XCTAssertEqual(card.appFile, "Renamed Ibis Nightly.app")
        XCTAssertEqual(card.displayFolderPath, "\u{2066}/\u{2068}invented\u{2069}/\u{2068}Tools & Références\u{2069}\u{2069}")
        XCTAssertTrue(PickerWords.text(.accessAdd, card.appFile).contains(card.appFile))
        card.showAppInFinder()
        XCTAssertEqual(shown, app)
    }

    @MainActor
    func testArabicFolderComponentsKeepPathOrderInBothWritingDirections() throws {
        let app = URL(fileURLWithPath: "/Applications/مراجع/أدوات/Ibis.app", isDirectory: true)
        var shown: URL?
        let card = PermissionCard(appURL: app, reveal: { shown = $0 }, close: {})

        let contexts: [(String, NSWritingDirection)] = [("Folder: ", .leftToRight), ("المجلد: ", .rightToLeft)]
        for (prefix, direction) in contexts {
            let text = prefix + card.displayFolderPath
            let paragraph = NSMutableParagraphStyle()
            paragraph.baseWritingDirection = direction
            let line = CTLineCreateWithAttributedString(NSAttributedString(
                string: text,
                attributes: [.paragraphStyle: paragraph]
            ))
            let parent = try XCTUnwrap(text.range(of: "مراجع")).lowerBound.utf16Offset(in: text)
            let child = try XCTUnwrap(text.range(of: "أدوات")).lowerBound.utf16Offset(in: text)
            // Measure inside each run, where there is only one caret position.
            XCTAssertLessThan(
                CTLineGetOffsetForStringIndex(line, parent + 1, nil),
                CTLineGetOffsetForStringIndex(line, child + 1, nil),
                "The parent folder should be to the left of its child in \(direction)."
            )
        }

        card.showAppInFinder()
        XCTAssertEqual(shown?.absoluteString, app.absoluteString)
    }
}
