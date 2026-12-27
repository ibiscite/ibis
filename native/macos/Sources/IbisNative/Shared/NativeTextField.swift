import AppKit
import SwiftUI

/// An AppKit text field for places that need exact focus and caret control.
/// SwiftUI lays it out; the field itself is the system's.
struct NativeTextField: NSViewRepresentable {
    enum Style { case launcher, search, rounded, inset }

    let text: String
    var selectAllOnChange = false
    var focusOnAttach = false
    var placeholder = ""
    var label = ""
    var style = Style.rounded
    var font = NSFont.systemFont(ofSize: NSFont.systemFontSize)
    /// The launcher's Clear button centres in a trailing column this wide, as row actions do.
    var trailingColumn: CGFloat = 0
    /// The text stops this far short of that column, as a row's words stop short of its actions.
    var trailingGap: CGFloat = 0
    var hidesClearButton = false
    var register: (NSTextField) -> Void = { _ in }
    var clicked: (() -> Void)?
    var command: ((Selector) -> Bool)?
    var menuItems: (() -> [NSMenuItem])?
    var composing: (() -> Void)?
    let change: (String) -> Void

    func makeNSView(context: Context) -> NSTextField {
        let field: NSTextField
        switch style {
        case .launcher, .search:
            let search = SearchField()
            if style == .launcher {
                search.cell = LauncherSearchCell(textCell: "")
                search.isEditable = true
            }
            search.focusOnAttach = focusOnAttach
            search.sendsSearchStringImmediately = true
            search.target = context.coordinator
            search.action = #selector(Coordinator.searchChanged(_:))
            if style == .launcher {
                search.isBordered = false
                search.isBezeled = false
                search.drawsBackground = false
                search.focusRingType = .none
                (search.cell as? NSSearchFieldCell)?.searchButtonCell = nil
            }
            field = search
        case .rounded, .inset:
            let entry = ClickableField()
            entry.focusOnAttach = focusOnAttach
            entry.clicked = { [weak coordinator = context.coordinator] in coordinator?.parent.clicked?() }
            entry.isBezeled = style == .rounded
            if style == .rounded {
                entry.bezelStyle = .roundedBezel
            } else {
                entry.isBordered = false
                entry.drawsBackground = false
                entry.focusRingType = .exterior
            }
            field = entry
        }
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
        (field as? SearchField)?.menuItems = menuItems
        if field.isEnabled != context.environment.isEnabled { field.isEnabled = context.environment.isEnabled }
        if field.font != font { field.font = font }
        if style == .launcher {
            let size: NSControl.ControlSize = switch context.environment.controlSize {
            case .extraLarge: .extraLarge
            case .large: .large
            case .small: .small
            case .mini: .mini
            default: .regular
            }
            if field.controlSize != size {
                field.controlSize = size
                (field.cell as? NSSearchFieldCell)?.cancelButtonCell?.controlSize = size
            }
            if let cell = field.cell as? LauncherSearchCell,
               cell.trailingColumn != trailingColumn || cell.trailingGap != trailingGap || cell.hidesClearButton != hidesClearButton {
                cell.trailingColumn = trailingColumn
                cell.trailingGap = trailingGap
                cell.hidesClearButton = hidesClearButton
                field.needsLayout = true
                field.needsDisplay = true
            }
            let alignment: NSTextAlignment = context.environment.layoutDirection == .rightToLeft ? .right : .left
            if field.alignment != alignment {
                field.alignment = alignment
                (field.currentEditor() as? NSTextView)?.alignment = alignment
            }
        }
        field.placeholderString = placeholder
        field.setAccessibilityLabel(label.isEmpty ? placeholder : label)
        if field.stringValue != text, (field.currentEditor() as? NSTextView)?.hasMarkedText() != true {
            field.stringValue = text
            if let editor = field.currentEditor() {
                editor.string = text
                editor.selectedRange = selectAllOnChange
                    ? NSRange(location: 0, length: text.utf16.count)
                    : NSRange(location: text.utf16.count, length: 0)
            }
        }
        (field as? SearchField)?.fitEditor()
    }

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    static func ownsSearchField(_ field: NSSearchField) -> Bool { field is SearchField }

    /// Where a field's text starts inside it: the system field editor's line
    /// padding. Text beside a field subtracts it to share the field's text edge.
    @MainActor static let textInset: CGFloat = {
        let editor = NSWindow().fieldEditor(true, for: nil) as? NSTextView
        return editor?.textContainer?.lineFragmentPadding ?? 0
    }()

    /// Where a single-line field's baseline sits: the field centres its line.
    /// SwiftUI's own measure of a hosted field's baseline can come back
    /// infinite mid-layout, which a baseline-aligned stack cannot place.
    static func baseline(inHeight height: CGFloat, font: NSFont) -> CGFloat {
        (height / 2 + (font.ascender + font.descender) / 2).rounded()
    }

    private final class SearchField: NSSearchField {
        var menuItems: (() -> [NSMenuItem])?

        // The shared field editor asks its delegate for the contextual menu.
        // Keep AppKit’s editing, spelling and writing commands.
        @objc(textView:menu:forEvent:atIndex:)
        func editingMenu(_ view: NSTextView, menu: NSMenu, event: NSEvent, index: Int) -> NSMenu? {
            guard let items = menuItems?(), !items.isEmpty else { return menu }
            menu.addItem(.separator())
            for item in items { menu.addItem(item) }
            return menu
        }

        var focusOnAttach = false

        /// The borderless launcher has no bezel to align by: SwiftUI places its
        /// frame exactly, so its text and Clear sit on the picker's columns.
        override var alignmentRectInsets: NSEdgeInsets {
            cell is LauncherSearchCell ? NSEdgeInsetsZero : super.alignmentRectInsets
        }

        override func layout() {
            super.layout()
            fitEditor()
        }

        func fitEditor() {
            guard let cell = cell as? LauncherSearchCell,
                  let viewport = currentEditor()?.superview as? NSClipView, viewport.superview === self else { return }
            let text = cell.searchTextRect(forBounds: bounds)
            guard !text.isEmpty else { return }
            // Trim only the side Clear is on; the system keeps the text's own start.
            var frame = viewport.frame
            if cell.cancelButtonRect(forBounds: bounds).midX < bounds.midX {
                let maxX = frame.maxX
                frame.origin.x = max(frame.minX, text.minX)
                frame.size.width = max(0, maxX - frame.minX)
            } else {
                frame.size.width = max(0, min(frame.maxX, text.maxX) - frame.minX)
            }
            if frame != viewport.frame { viewport.frame = frame }
        }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            if focusOnAttach, window != nil {
                DispatchQueue.main.async { [weak self] in self?.focus(caretAtEnd: true) }
            }
        }
    }

    private final class LauncherSearchCell: NSSearchFieldCell {
        var trailingColumn: CGFloat = 0
        var trailingGap: CGFloat = 0
        var hidesClearButton = false

        /// Clear centres in the trailing column, over the rows' action buttons.
        override func cancelButtonRect(forBounds rect: NSRect) -> NSRect {
            guard !hidesClearButton else { return .zero }
            var button = super.cancelButtonRect(forBounds: rect)
            guard trailingColumn > 0, !button.isEmpty else { return button }
            let centre = button.midX < rect.midX ? rect.minX + trailingColumn / 2 : rect.maxX - trailingColumn / 2
            button.origin.x = centre - button.width / 2
            return button
        }

        override func searchTextRect(forBounds rect: NSRect) -> NSRect {
            let text = super.searchTextRect(forBounds: rect)
            let clear = cancelButtonRect(forBounds: rect)
            guard !clear.isEmpty else { return text }
            // The borderless editor leaves Clear's whole column, and a gap before it, to Clear.
            let leading = clear.midX < rect.midX
            let reserved = trailingColumn > 0 ? trailingColumn + trailingGap : 0
            let minX = leading ? max(rect.minX + reserved, clear.maxX) : rect.minX
            let maxX = leading ? rect.maxX : min(rect.maxX - reserved, clear.minX)
            return text.intersection(NSRect(x: minX, y: rect.minY, width: max(0, maxX - minX), height: rect.height))
        }
    }

    private final class ClickableField: NSTextField {
        var clicked: (() -> Void)?
        var focusOnAttach = false

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            if focusOnAttach, window != nil {
                DispatchQueue.main.async { [weak self] in self?.focus(caretAtEnd: true) }
            }
        }

        override func mouseDown(with event: NSEvent) {
            clicked?()
            super.mouseDown(with: event)
        }
    }

    @MainActor
    final class Coordinator: NSObject, NSTextFieldDelegate {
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
            if composing(field) { parent.composing?() }
            else { parent.change(field.stringValue) }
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
