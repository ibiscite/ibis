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
        XCTAssertEqual(card.folderPath, "/invented/Tools & Références")
        XCTAssertTrue(PickerWords.text(.accessAdd, card.appFile).contains(card.appFile))
        card.showAppInFinder()
        XCTAssertEqual(shown, app)
    }
}
