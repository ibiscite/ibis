import SwiftUI

struct HomeActionButton: View {
    @ObservedObject var store: HomeStore
    let action: HomeAction
    var finding: Int?
    var symbol: String?

    var body: some View {
        Button(action: perform) {
            if let symbol {
                Label(action.label, systemImage: symbol)
            } else {
                Text(action.label)
            }
        }
        .accessibilityIdentifier(action.labelId)
        .accessibilityHint(action.help)
        .help(action.help)
        .disabled(store.busy)
        .onChange(of: store.busy, initial: true) { _, busy in
            if !busy { store.didShowAction?(action, perform) }
        }
    }

    private func perform() {
        store.perform(action, finding: finding)
    }
}

struct HomeActionList: View {
    @ObservedObject var store: HomeStore
    let actions: [HomeAction]

    var body: some View {
        ForEach(actions, id: \.labelId) { action in
            HomeActionButton(store: store, action: action)
        }
    }
}

extension HomeDocument {
    var checkAction: HomeAction? {
        actions.first {
            if case .checkDocument = $0.target { return true }
            return false
        }
    }
}
