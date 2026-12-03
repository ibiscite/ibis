import SwiftUI

enum PickerControl: Hashable {
    case actions, format, citation, references, delivery
    case notice(PickerCommand)
}

/// The keyboard belongs to search unless a footer or notice control that can hold it has it.
extension PickerStore {
    /// Whether `control` is drawn and can take keys now. The view draws and enables
    /// controls from this. A control keeps focus while the library reopens.
    func canHoldFocus(_ control: PickerControl, focused: PickerControl?) -> Bool {
        let footer = showsFooter && !practicing
        let reopening = isOpening && focused == control
        return switch control {
        case .format: footer && (canRun(.format) || reopening)
        case .delivery: footer && (canRun(optionHeld ? .copy : .deliver) || reopening)
        case .actions: footer
        case .citation: footer && state?.preview?.text.isEmpty == false
        case .references: footer && added.count > 1
        case .notice(let command): noticeCommands.contains(command) && canRun(command)
        }
    }

    /// Moves the keyboard from search to `control` when it can hold it now.
    func moveKeyboardFocus(to control: PickerControl) {
        guard canHoldFocus(control, focused: nil) else { return }
        panel?.keyboardFocus?.wrappedValue = control
    }

    /// The panel runs this after every state change. SwiftUI can keep naming a control
    /// that has left or can no longer act; search then takes the keyboard back.
    func reconcileKeyboardFocus() {
        guard let focus = panel?.keyboardFocus, let control = focus.wrappedValue,
              !canHoldFocus(control, focused: control) else { return }
        focus.wrappedValue = nil
        restoreSearchFocus()
    }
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
