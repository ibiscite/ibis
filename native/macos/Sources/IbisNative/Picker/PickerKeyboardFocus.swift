import SwiftUI

enum PickerControl: Hashable {
    case actions, format, citation, references, delivery
    case notice(PickerCommand)
}

extension View {
    /// Explicit focus also works when macOS Keyboard Navigation is off.
    /// Full Keyboard Access can still press the underlying native button.
    func pickerKeyboardFocus(enabled: Bool = true, activate: @escaping () -> Void) -> some View {
        focusable(enabled)
            .onKeyPress(keys: [.space, .return], phases: .down) { press in
                guard enabled, press.modifiers.intersection([.command, .option, .control, .shift]).isEmpty else {
                    return .ignored
                }
                activate()
                return .handled
            }
    }
}

extension PickerTextAction {
    func pickerKeyboardFocus(enabled: Bool = true) -> some View {
        pickerKeyboardFocus(enabled: enabled, activate: perform)
    }
}
