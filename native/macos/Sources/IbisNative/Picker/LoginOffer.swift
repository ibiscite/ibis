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

    func recordCitationDelivery(_ receipt: DeliveryReceipt) {
        guard receipt.countsForLogin else { return }
        if completedDeliveries < UInt64(Int.max) { completedDeliveries += 1 }
    }

    func canRegister() -> Bool {
        loginItem.refresh()
        return loginItem.status == .off
    }

    func register() {
        loginItem.setEnabled(true)
    }
}
