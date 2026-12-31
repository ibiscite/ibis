import AppKit
import SwiftUI

/// Words typed in a form are nowhere else, so Ibis stays open over them.
/// A form is a sheet: whatever a person types in one counts, except in a search field.
@MainActor
final class FormHold: NSObject, ObservableObject {
    static let shared = FormHold()

    /// A form held Quit back, so it says what to do.
    @Published private(set) var holding = false
    private let typed = NSHashTable<NSWindow>.weakObjects()

    func start() {
        let center = NotificationCenter.default
        // AppKit sends this for what a person types, not for text that Ibis fills in.
        center.addObserver(self, selector: #selector(textChanged(_:)), name: NSText.didChangeNotification, object: nil)
        center.addObserver(self, selector: #selector(sheetEnded(_:)), name: NSWindow.didEndSheetNotification, object: nil)
    }

    @objc private func textChanged(_ notification: Notification) {
        guard let text = notification.object as? NSTextView, !(text.delegate is NSSearchField),
              let form = text.window, form.sheetParent != nil else { return }
        typed.add(form)
    }

    @objc private func sheetEnded(_ notification: Notification) {
        // A file panel on top of a form ends too, and leaves the form open.
        DispatchQueue.main.async { [self] in
            for form in typed.allObjects where form.sheetParent == nil { typed.remove(form) }
            if typed.allObjects.isEmpty { holding = false }
        }
    }

    /// Brings a form with typed words to the front, says in it what to do, and tells whether there was one.
    /// With a window, only the forms on that window count.
    func hold(on window: NSWindow? = nil) -> Bool {
        for form in typed.allObjects {
            guard var parent = form.sheetParent else { continue }
            while let next = parent.sheetParent { parent = next }
            if let window, window !== parent { continue }
            holding = true
            if parent.isMiniaturized { parent.deminiaturize(nil) }
            parent.makeKeyAndOrderFront(nil)
            NSApp.activate()
            NoticeHUD.announce(SettingsDeclaration.text("home-form-open"))
            return true
        }
        return false
    }
}

extension View {
    /// Says above a form why Ibis stayed open.
    func saysWhenHeld() -> some View { modifier(HeldForm()) }
}

private struct HeldForm: ViewModifier {
    @ObservedObject private var hold = FormHold.shared

    func body(content: Content) -> some View {
        VStack(spacing: 0) {
            if hold.holding {
                Label(SettingsDeclaration.text("home-form-open"), systemImage: "exclamationmark.triangle")
                    .fixedSize(horizontal: false, vertical: true)
                    .padding([.top, .horizontal])
            }
            content
        }
    }
}
