import SwiftUI

struct HomeActionButton: View {
    @ObservedObject var store: HomeStore
    let action: HomeAction
    var finding: Int?
    var compact = true
    var symbol: String?

    var body: some View {
        Button(action: perform) {
            if let symbol {
                Label(action.shortLabel, systemImage: symbol)
            } else {
                Text(compact ? action.shortLabel : action.label)
            }
        }
        .accessibilityIdentifier(action.labelId)
        .accessibilityLabel(action.accessibleName)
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
    var compact = true

    var body: some View {
        ForEach(actions, id: \.labelId) { action in
            HomeActionButton(store: store, action: action, compact: compact)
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
