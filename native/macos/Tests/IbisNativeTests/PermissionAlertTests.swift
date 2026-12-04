import AppKit
import XCTest
@testable import IbisNative

final class PermissionAlertTests: XCTestCase {
    @MainActor
    func testTheAlertSaysWhyAndOpensSettingsByDefault() {
        let alert = PermissionHelper.alert()

        XCTAssertEqual(alert.buttons.map(\.title), [PickerWords.text(.openSystemSettings), PickerWords.text(.cancel)])
        XCTAssertEqual(alert.buttons.first?.keyEquivalent, "\r")
        XCTAssertEqual(alert.informativeText, PickerWords.text(.accessWhy, AppIconDrag.appName))
        XCTAssertNil(alert.accessoryView, "the alert shows the app's icon once; the guide carries the one to drag")
    }

    @MainActor
    func testTheGuideSitsBesideSystemSettingsAndPointsAtIt() {
        let area = NSRect(x: 0, y: 0, width: 1600, height: 1000)
        let guide = NSSize(width: 340, height: 110)

        let left = NSRect(x: 100, y: 200, width: 700, height: 600)
        XCTAssertEqual(PermissionGuide.side(of: left, in: area, guide: guide), .leading)
        let leftOrigin = PermissionGuide.origin(size: guide, beside: left, side: .leading, in: area)
        XCTAssertEqual(leftOrigin.x, left.maxX)
        XCTAssertEqual(leftOrigin.y + guide.height / 2, left.maxY - left.height / 4)

        let right = NSRect(x: 850, y: 200, width: 700, height: 600)
        XCTAssertEqual(PermissionGuide.side(of: right, in: area, guide: guide), .trailing)
        XCTAssertEqual(PermissionGuide.origin(size: guide, beside: right, side: .trailing, in: area).x, right.minX - guide.width)

        let wide = NSRect(x: 0, y: 0, width: 1500, height: 1000)
        XCTAssertEqual(PermissionGuide.side(of: wide, in: area, guide: guide), .above)
        let inside = PermissionGuide.origin(size: guide, beside: wide, side: .above, in: area)
        XCTAssertTrue(area.contains(NSRect(origin: inside, size: guide)), "the guide stays on screen")
    }

    @MainActor
    func testTheIconDragsTheRunningCopyOnTheFirstClick() {
        let app = URL(fileURLWithPath: "/invented/Tools & Références/Renamed Ibis Nightly.app", isDirectory: true)
        let icon = AppIconDrag(appURL: app)

        XCTAssertEqual(icon.appURL, app)
        XCTAssertTrue(icon.acceptsFirstMouse(for: nil))
        XCTAssertGreaterThan(icon.frame.width, 0)
    }

    @MainActor
    func testIbisStaysBusyUntilTheGuideCloses() throws {
        let helper = PermissionHelper()
        XCTAssertFalse(helper.isShowing)

        helper.showGuide()
        XCTAssertTrue(helper.isShowing, "an update must not restart Ibis while the guide is open")

        let guide = try XCTUnwrap(NSApp.windows.first { $0.isVisible && $0.isFloatingPanel })
        guide.performClose(nil)
        XCTAssertFalse(helper.isShowing)
        XCTAssertFalse(guide.isVisible)
    }
}
