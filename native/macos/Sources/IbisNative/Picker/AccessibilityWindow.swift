import AppKit
import ApplicationServices
import CryptoKit

enum AccessibilityWindow {
    /// The first question an app asks Accessibility takes about 40 ms, which is most of the time the picker has
    /// to learn what is selected. Asked at launch, it never makes the first shortcut copy instead of paste.
    static func warmUp() {
        guard AXIsProcessTrusted() else { return }
        DispatchQueue.global(qos: .utility).async {
            var ignored: CFTypeRef?
            AXUIElementCopyAttributeValue(AXUIElementCreateSystemWide(), kAXFocusedApplicationAttribute as CFString, &ignored)
        }
    }

    private static func focusedWindow(of app: NSRunningApplication) -> AXUIElement? {
        guard AXIsProcessTrusted() else { return nil }
        let element = AXUIElementCreateApplication(app.processIdentifier)
        AXUIElementSetMessagingTimeout(element, 0.06)
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, kAXFocusedWindowAttribute as CFString, &value) == .success,
              let value, CFGetTypeID(value) == AXUIElementGetTypeID() else { return nil }
        return (value as! AXUIElement)
    }

    @MainActor struct WordDestination {
        struct Binding: Sendable {
            let path: String?
            let title: String?
        }

        private let app: NSRunningApplication
        private let window: AXUIElement
        private let binding: Binding

        init?(_ app: NSRunningApplication) {
            guard app.bundleIdentifier?.lowercased() == "com.microsoft.word",
                  let window = AccessibilityWindow.focusedWindow(of: app) else { return nil }
            let path = AccessibilityWindow.documentURL(window)?.path
            let title = AccessibilityWindow.title(window).flatMap { $0.isEmpty ? nil : $0 }
            guard path != nil || title?.isEmpty == false else { return nil }
            self.app = app
            self.window = window
            self.binding = Binding(path: path, title: title)
        }

        var active: Binding? {
            guard NSWorkspace.shared.frontmostApplication?.processIdentifier == app.processIdentifier,
                  let current = AccessibilityWindow.focusedWindow(of: app), CFEqual(current, window) else { return nil }
            if let path = binding.path {
                guard AccessibilityWindow.documentURL(current)?.path == path else { return nil }
            }
            if let title = binding.title {
                guard AccessibilityWindow.title(current) == title else { return nil }
            }
            return binding
        }
    }

    static func documentURL(_ app: NSRunningApplication) -> URL? {
        focusedWindow(of: app).flatMap(documentURL)
    }

    private static func documentURL(_ window: AXUIElement) -> URL? {
        AXUIElementSetMessagingTimeout(window, 0.06)
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(window, kAXDocumentAttribute as CFString, &value) == .success,
              let path = value as? String, let url = URL(string: path),
              url.isFileURL, !url.lastPathComponent.isEmpty else { return nil }
        return url.standardizedFileURL
    }

    /// The focused window's title, for apps that do not report a document.
    static func title(_ app: NSRunningApplication) -> String? {
        focusedWindow(of: app).flatMap(title)
    }

    private static func title(_ window: AXUIElement) -> String? {
        AXUIElementSetMessagingTimeout(window, 0.06)
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(window, kAXTitleAttribute as CFString, &value) == .success else { return nil }
        return value as? String
    }

    static func historyDocument(_ url: URL) -> PickerHistoryDocument {
        let identity = SHA256.hash(data: Data(url.path.utf8))
            .map { String(format: "%02x", $0) }.joined()
        return PickerHistoryDocument(identity: identity, name: url.lastPathComponent)
    }

    static func bounds(of app: NSRunningApplication) -> CGRect? {
        guard let window = focusedWindow(of: app) else { return nil }
        var position: CFTypeRef?
        var size: CFTypeRef?
        var point = CGPoint.zero
        var extent = CGSize.zero
        guard AXUIElementCopyAttributeValue(window, kAXPositionAttribute as CFString, &position) == .success,
              AXUIElementCopyAttributeValue(window, kAXSizeAttribute as CFString, &size) == .success,
              let position, let size, CFGetTypeID(position) == AXValueGetTypeID(), CFGetTypeID(size) == AXValueGetTypeID(),
              AXValueGetValue(position as! AXValue, .cgPoint, &point),
              AXValueGetValue(size as! AXValue, .cgSize, &extent) else { return nil }
        return CGRect(origin: point, size: extent)
    }
}
