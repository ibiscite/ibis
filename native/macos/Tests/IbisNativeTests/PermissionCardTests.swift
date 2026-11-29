import SwiftUI
import XCTest
@testable import IbisNative

final class PermissionCardTests: XCTestCase {
    @MainActor
    func testPermissionCardShowsHowToAddAndReopenTheRunningCopy() {
        let app = PermissionCard.appName
        let expected: (add: String, finder: String, recovery: String) = switch PickerWords.language {
        case .enUS:
            ("If it’s missing, click + in Accessibility, select this copy of \(app), and click Open.",
             "Show in Finder",
             "If the switch is already on, quit and reopen \(app). Until then, citations are copied for ⌘V.")
        case .de:
            ("Falls die App fehlt, klicken Sie in „Bedienungshilfen“ auf +, wählen Sie diese Kopie von \(app) aus und klicken Sie auf „Öffnen“.",
             "Im Finder zeigen",
             "Wenn der Schalter schon an ist, beenden Sie \(app) und öffnen Sie es erneut. Bis dahin werden Zitate zum Einfügen mit ⌘V kopiert.")
        case .ar:
            ("إذا لم يظهر في القائمة، اضغط على + في تسهيلات الاستخدام، وحدّد هذه النسخة من \(app)، ثم اضغط على «فتح».",
             "إظهار في Finder",
             "إذا كانت الصلاحية مفعّلة، أغلق \(app) وافتحه مجددًا. حتى ذلك الحين، تُنسخ الاستشهادات للصقها بـ ⌘V.")
        }

        let card = PermissionCard(close: {})
        XCTAssertEqual(card.addText, Text(verbatim: expected.add))
        XCTAssertEqual(PickerWords.text(.showInFinder), expected.finder)
        XCTAssertEqual(card.recoveryText, Text(verbatim: expected.recovery))
    }
}
