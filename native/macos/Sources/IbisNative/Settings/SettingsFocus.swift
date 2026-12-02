import SwiftUI

/// Where the keyboard goes once Settings has opened a row.
enum SettingsFocus: Equatable {
    /// The row's SwiftUI control.
    case control(SettingsRowId)
    /// The native Library button, an AppKit view.
    case libraryAction
    /// The control cannot hold focus, so the responder that asked keeps it: the search field after a search.
    case unchanged
}

extension SettingsRow {
    /// AppKit lets menus and segmented controls take focus only with Keyboard navigation on.
    /// Switches, status, buttons and the Library action take it either way, and Space acts on them.
    func focus(keyboardNavigation: Bool) -> SettingsFocus {
        switch control {
        case .libraryList: .libraryAction
        case .choice: keyboardNavigation ? .control(id) : .unchanged
        case .switch, .permissionStatus, .shortcutRecorder: .control(id)
        }
    }
}

extension View {
    /// Explicit focus also works when macOS Keyboard navigation is off; Space acts as a click.
    /// Full Keyboard Access can still press the underlying native button.
    func settingsKeyboardFocus(activate: @escaping () -> Void) -> some View {
        focusable()
            .onKeyPress(keys: [.space], phases: .down) { press in
                guard press.modifiers.intersection([.command, .option, .control, .shift]).isEmpty else {
                    return .ignored
                }
                Task { @MainActor in activate() }
                return .handled
            }
    }

    /// Moves focus to `row` while a request for it is pending: from when the control appears or is enabled,
    /// and again when the window becomes key.
    func settingsFocusRequest(_ row: SettingsRowId, preferences: NativePreferences,
                              focus: @escaping (SettingsRowId) -> Void) -> some View {
        modifier(SettingsFocusRequest(row: row, preferences: preferences, focus: focus))
    }
}

private struct SettingsFocusRequest: ViewModifier {
    @Environment(\.isEnabled) private var enabled
    let row: SettingsRowId
    @ObservedObject var preferences: NativePreferences
    let focus: (SettingsRowId) -> Void

    private struct Attempt: Equatable {
        let ready: Bool
        let keyWindow: Int
    }

    func body(content: Content) -> some View {
        content.task(id: Attempt(ready: enabled && preferences.focusRequest == row,
                                 keyWindow: preferences.keyWindowRevision)) {
            guard enabled, preferences.focusRequest == row else { return }
            // SwiftUI can drop a focus write without saying so; write again each frame until it is reported,
            // and give up after a while so a control that cannot hold focus never takes it later.
            let deadline = ContinuousClock.now + .seconds(3)
            while ContinuousClock.now < deadline {
                await Task.yield()
                guard !Task.isCancelled, preferences.focusRequest == row else { return }
                if preferences.focused == row {
                    preferences.focusChanged(to: row)
                    return
                }
                focus(row)
                try? await Task.sleep(for: .milliseconds(16))
            }
            if !Task.isCancelled { preferences.dropFocusRequest() }
        }
    }
}
