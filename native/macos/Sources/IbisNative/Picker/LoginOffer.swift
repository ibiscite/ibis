import Combine
import Foundation

/// Remembers the Mac picker's offer separately from the login item managed by macOS.
@MainActor
final class LoginOffer: ObservableObject {
    enum Answer { case turnOn, notNow }

    private enum Progress: Int {
        case noDeliveries = 0
        case oneDelivery
        case twoDeliveries
        case eligible
        case retired
    }

    private static let progressKey = "openAtLoginOfferProgress"
    private let defaults: UserDefaults
    @Published private var progress: Progress {
        didSet { defaults.set(progress.rawValue, forKey: Self.progressKey) }
    }

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        progress = Progress(rawValue: defaults.integer(forKey: Self.progressKey)) ?? .noDeliveries
    }

    func recordCitationDelivery() {
        switch progress {
        case .noDeliveries: progress = .oneDelivery
        case .oneDelivery: progress = .twoDeliveries
        case .twoDeliveries: progress = .eligible
        case .eligible, .retired: break
        }
    }

    func shouldShow(for status: LoginItemStatus) -> Bool {
        progress == .eligible && status == .off
    }

    func answer(_ answer: Answer, using loginItem: LoginItem) {
        guard progress == .eligible else { return }
        progress = .retired
        if answer == .turnOn { loginItem.setEnabled(true) }
    }
}
