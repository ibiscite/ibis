import SwiftUI

enum PickerControl: Hashable {
    case actions, format, citation, references, delivery
    case clearSearch
    case filter(UInt64)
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
        case .clearSearch: searchVisible && !isOpening && !query.isEmpty
        case .filter(let start): screen?.filters.contains { $0.start == start } == true
        case .format: footer && (canRun(.format) || reopening)
        case .delivery: footer && (canRun(optionHeld ? .copy : .deliver) || reopening)
        case .actions: footer
        case .citation: footer && screen?.preview?.text.isEmpty == false
        case .references: showsSearchOptions && screen?.chosenLabel != nil
        case .notice(let command): noticeCommands.contains(command) && canRun(command)
        }
    }

    /// Moves the keyboard from search to `control` when it can hold it now.
    func moveKeyboardFocus(to control: PickerControl) {
        guard canHoldFocus(control, focused: nil) else { return }
        panel?.keyboardFocus?.wrappedValue = control
    }

    /// Tab from search: the first control after it, in the order the eye reads them.
    /// False when no picker control can take the keyboard now.
    func focusAfterSearch() -> Bool {
        let filters = (screen?.filters ?? []).map { PickerControl.filter($0.start) }
        let order: [PickerControl] = [.clearSearch] + filters + [.references] + shownNoticeCommands.map { .notice($0) }
            + [.citation, .format, .actions, .delivery]
        guard let next = order.first(where: { canHoldFocus($0, focused: nil) }) else { return false }
        moveKeyboardFocus(to: next)
        return true
    }

    /// The panel runs this after every state change. SwiftUI can keep naming a control
    /// that has left or can no longer act; search then takes the keyboard back.
    func reconcileKeyboardFocus() {
        guard let control = panel?.keyboardFocus?.wrappedValue, !canHoldFocus(control, focused: control) else { return }
        returnKeyboardToSearch()
    }

    /// The view reports each focus change. When the focused control leaves, SwiftUI can
    /// move focus on to the next one; only the person moves between controls, so search
    /// takes the keyboard back.
    func keyboardFocusMoved(from previous: PickerControl?, to next: PickerControl?) {
        guard let previous, next != nil, !canHoldFocus(previous, focused: previous) else { return }
        returnKeyboardToSearch()
    }

    private func returnKeyboardToSearch() {
        panel?.keyboardFocus?.wrappedValue = nil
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
