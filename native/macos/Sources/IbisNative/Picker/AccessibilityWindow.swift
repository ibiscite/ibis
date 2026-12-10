import AppKit
import ApplicationServices
import CryptoKit

enum AccessibilityWindow {
    private static func focusedWindow(of app: NSRunningApplication) -> AXUIElement? {
        guard AXIsProcessTrusted() else { return nil }
        let element = AXUIElementCreateApplication(app.processIdentifier)
        AXUIElementSetMessagingTimeout(element, 0.06)
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, kAXFocusedWindowAttribute as CFString, &value) == .success,
              let value, CFGetTypeID(value) == AXUIElementGetTypeID() else { return nil }
        return (value as! AXUIElement)
    }

    static func documentURL(_ app: NSRunningApplication) -> URL? {
        guard let window = focusedWindow(of: app) else { return nil }
        AXUIElementSetMessagingTimeout(window, 0.06)
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(window, kAXDocumentAttribute as CFString, &value) == .success,
              let path = value as? String, let url = URL(string: path),
              url.isFileURL, !url.lastPathComponent.isEmpty else { return nil }
        return url.standardizedFileURL
    }

    /// The focused window's title, for apps that do not report a document.
    static func title(_ app: NSRunningApplication) -> String? {
        guard let window = focusedWindow(of: app) else { return nil }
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
