import AppKit
import SwiftUI

/// An AppKit text field for places that need exact focus and caret control.
/// SwiftUI lays it out; the field itself is the system's.
struct NativeTextField: NSViewRepresentable {
    let text: String
    var focusOnAttach = false
    var placeholder = ""
    var label = ""
    var font = NSFont.systemFont(ofSize: NSFont.systemFontSize)
    var register: (NSTextField) -> Void = { _ in }
    var command: ((Selector) -> Bool)?
    let change: (String) -> Void

    func makeNSView(context: Context) -> NSTextField {
        let field = SearchField()
        field.focusOnAttach = focusOnAttach
        field.sendsSearchStringImmediately = true
        field.target = context.coordinator
        field.action = #selector(Coordinator.searchChanged(_:))
        field.delegate = context.coordinator
        field.usesSingleLineMode = true
        field.lineBreakMode = .byTruncatingTail
        field.cell?.isScrollable = true
        field.setContentHuggingPriority(.defaultLow, for: .horizontal)
        field.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        register(field)
        return field
    }

    func updateNSView(_ field: NSTextField, context: Context) {
        context.coordinator.parent = self
        if field.isEnabled != context.environment.isEnabled { field.isEnabled = context.environment.isEnabled }
        if field.font != font { field.font = font }
        field.setSearchPrompt(placeholder)
        field.setAccessibilityLabel(label.isEmpty ? placeholder : label)
        if field.stringValue != text, (field.currentEditor() as? NSTextView)?.hasMarkedText() != true {
            field.stringValue = text
            if let editor = field.currentEditor() {
                editor.string = text
                editor.selectedRange = NSRange(location: text.utf16.count, length: 0)
            }
        }
    }

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    static func ownsSearchField(_ field: NSSearchField) -> Bool { field is SearchField }

    private final class SearchField: NSSearchField {
        var focusOnAttach = false

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            if focusOnAttach, window != nil {
                DispatchQueue.main.async { [weak self] in self?.focus(caretAtEnd: true) }
            }
        }
    }

    @MainActor
    final class Coordinator: NSObject, NSSearchFieldDelegate {
        var parent: NativeTextField
        init(_ parent: NativeTextField) { self.parent = parent }

        func control(_ control: NSControl, textView: NSTextView, doCommandBy commandSelector: Selector) -> Bool {
            (textView.hasMarkedText() ? nil : parent.command)?(commandSelector) ?? false
        }

        // Only committed text counts: while an input method composes (Japanese, Chinese, Korean),
        // the marked text is not the person's words yet. Committing it changes the text again.
        @objc func searchChanged(_ sender: NSSearchField) {
            guard !composing(sender) else { return }
            parent.change(sender.stringValue)
        }

        func controlTextDidChange(_ notification: Notification) {
            guard let field = notification.object as? NSTextField else { return }
            if !composing(field) { parent.change(field.stringValue) }
        }

        private func composing(_ field: NSTextField) -> Bool {
            (field.currentEditor() as? NSTextView)?.hasMarkedText() == true
        }
    }
}

extension NSTextField {
    var hasFocus: Bool {
        guard let window, let editor = currentEditor() else { return false }
        return window.firstResponder === editor
    }

    func focus(caretAtEnd: Bool = false) {
        guard let window, isEnabled else { return }
        if !hasFocus { window.makeFirstResponder(self) }
        guard caretAtEnd, let editor = currentEditor() else { return }
        editor.selectedRange = NSRange(location: editor.string.utf16.count, length: 0)
    }
}

extension NSTextField {
    func setSearchPrompt(_ prompt: String) {
        var style: [NSAttributedString.Key: Any] = [.foregroundColor: NSColor(supportingInk)]
        style[.font] = font
        let value = NSAttributedString(string: prompt, attributes: style)
        guard placeholderAttributedString != value else { return }
        placeholderAttributedString = value
    }
}
