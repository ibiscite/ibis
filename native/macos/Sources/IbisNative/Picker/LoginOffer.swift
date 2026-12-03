import CIbisNative
import Foundation

/// Reports native delivery results and the system's registration capability to the picker.
@MainActor
final class LoginOffer {
    private static let deliveryCountKey = "completedCitationDeliveries"
    private let defaults: PreferenceStore
    private let loginItem: LoginItem
    private(set) var completedDeliveries: UInt64 {
        didSet { defaults.set(Int(completedDeliveries), forKey: Self.deliveryCountKey) }
    }

    init(loginItem: LoginItem, defaults: PreferenceStore = UserDefaults.standard) {
        self.loginItem = loginItem
        self.defaults = defaults
        completedDeliveries = UInt64(max(0, defaults.integer(forKey: Self.deliveryCountKey)))
    }

    func recordCitationDelivery(_ result: IbisDelivery?, copyOnly: Bool, shown: IbisDelivery?, decision: IbisDelivery) {
        // A revoked or failed paste may still return Copied after writing the clipboard.
        if result != IbisPasted {
            guard result == IbisCopied,
                  copyOnly || (Self.isCopy(shown ?? IbisCopied) && Self.isCopy(decision)) else { return }
        }
        if completedDeliveries < UInt64(Int.max) { completedDeliveries += 1 }
    }

    private static func isCopy(_ decision: IbisDelivery) -> Bool {
        switch decision {
        case IbisCopied, IbisPasteOff, IbisNoTarget, IbisCopyOnly: true
        default: false
        }
    }

    func canRegister() -> Bool {
        loginItem.refresh()
        return loginItem.status == .off
    }

    func register() {
        loginItem.setEnabled(true)
    }
}
