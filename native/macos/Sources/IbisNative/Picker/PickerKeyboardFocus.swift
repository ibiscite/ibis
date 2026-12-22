import SwiftUI

enum PickerControl: Hashable {
    case actions, format, citation, delivery
    case noMatch(PickerActionId)
    case filter(UInt64)
    case completeScope(String)
    case notice(PickerCommand)
    case clientFix(PickerFix)
    case addition(PickerAdditionControl)
}

/// The keyboard belongs to search unless a footer or notice control that can hold it has it.
extension PickerStore {
    /// Whether `control` is drawn and can take keys now. The view draws and enables
    /// controls from this. Search owns the keyboard during a reload.
    func canHoldFocus(_ control: PickerControl, focused: PickerControl?) -> Bool {
        guard !isReloading else { return false }
        let footer = showsFooter && !practicing
        let reopening = isOpening && focused == control
        return switch control {
        case .filter(let start): screen?.filters.contains { $0.start == start } == true
        case .completeScope(let query): scopeSuggestions.contains { $0.query == query }
        case .format: footer && (canRun(.format) || reopening)
        case .delivery: footer && screen?.enterAction == .deliver
            && (choosingForHome ? settled && !citation.isEmpty : (canRun(optionHeld ? .copy : .deliver) || reopening))
        case .actions: footer
        case .citation: canOpenCitationDetails
        case .noMatch(let action): settled && !inPalette && screen?.empty?.kind == .noMatches
            && screen?.empty?.primary?.id == action && canRun(action)
        case .notice(let command): noticeCommands.contains(command) && canRun(command)
            && (engineNotice?.placement != .banner || clientProblem == nil)
        case .clientFix(let fix): screenRecordingFixes.contains(fix)
        case .addition(let control): additionControls.contains(control)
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
        let scope = scopeSuggestions.map { PickerControl.completeScope($0.query) }
        let noMatches = (screen?.empty?.primary).map { [PickerControl.noMatch($0.id)] } ?? []
        // The engine can publish a notice before SwiftUI installs its buttons.
        let notices = shownNoticeCommands.filter { anchors[.noticeAction($0)] != nil }.map { PickerControl.notice($0) }
        let headerActions = engineNotice?.placement == .banner && clientProblem == nil
            ? notices : screenRecordingFixes.map { PickerControl.clientFix($0) }
        let previewActions = engineNotice?.placement == .preview ? notices : []
        let earlierControls = scope + filters + headerActions + additionControls.map(PickerControl.addition)
        let order = earlierControls + noMatches + [.citation] + previewActions + [.format, .actions, .delivery]
        guard let next = order.first(where: { canHoldFocus($0, focused: nil) }) else { return false }
        moveKeyboardFocus(to: next)
        return true
    }

    /// The panel runs this after every state change. SwiftUI can keep naming a control
    /// that has left or can no longer act; search then takes the keyboard back.
    func reconcileKeyboardFocus() {
        if isReloading {
            if panel?.keyboardFocus?.wrappedValue != nil { panel?.keyboardFocus?.wrappedValue = nil }
            restoreSearchFocus()
            return
        }
        guard let control = panel?.keyboardFocus?.wrappedValue, !canHoldFocus(control, focused: control) else { return }
        returnKeyboardToSearch()
    }

    /// When a control leaves, SwiftUI may focus a different control or let AppKit
    /// select the entire search. Return the keyboard to the end of the query either way.
    func keyboardFocusMoved(from previous: PickerControl?) {
        guard let previous, !canHoldFocus(previous, focused: previous) else { return }
        returnKeyboardToSearch()
    }

    private func returnKeyboardToSearch() {
        panel?.keyboardFocus?.wrappedValue = nil
        restoreSearchFocus(evenWhenFocused: true)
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
