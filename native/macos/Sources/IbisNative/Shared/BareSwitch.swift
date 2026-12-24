import SwiftUI

/// A switch whose label is drawn beside it. SwiftUI takes the press away from
/// a switch with a hidden label, so VoiceOver could read it but not turn it.
struct BareSwitch<Label: View>: View {
    @Binding var isOn: Bool
    @ViewBuilder let label: Label

    var body: some View {
        Toggle(isOn: $isOn) { label }
            .toggleStyle(.switch)
            .labelsHidden()
            .accessibilityAction { isOn.toggle() }
    }
}

extension BareSwitch where Label == Text {
    init(_ title: String, isOn: Binding<Bool>) {
        self.init(isOn: isOn) { Text(title) }
    }
}
