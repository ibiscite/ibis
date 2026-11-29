import SwiftUI
import XCTest
@testable import IbisNative

final class PermissionCardTests: XCTestCase {
    @MainActor
    func testPermissionCardShowsHowToRecoverWhenTheSwitchIsAlreadyOn() {
        let app = PermissionCard.appName
        let expected = switch PickerWords.language {
        case .enUS:
            "If the switch is already on, quit and reopen \(app). Until then, citations are copied for ⌘V."
        case .de:
            "Wenn der Schalter schon an ist, beenden Sie \(app) und öffnen Sie es erneut. Bis dahin werden Zitate zum Einfügen mit ⌘V kopiert."
        case .ar:
            "إذا كانت الصلاحية مفعّلة، أغلق \(app) وافتحه مجددًا. حتى ذلك الحين، تُنسخ الاستشهادات للصقها بـ ⌘V."
        }

        let card = PermissionCard(close: {})
        XCTAssertEqual(card.recoveryText, Text(verbatim: expected))
    }
}
