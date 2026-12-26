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

    /// How long an app may take to answer one question, in seconds.
    private static let patience: Float = 0.06
    /// Word answers late while it works on a long document or after a citation.
    /// Its silence must not read as "another window", which loses the citation.
    private static let wordPatience: Float = 0.5

    private static func focusedWindow(of app: NSRunningApplication, patience: Float = patience) -> AXUIElement? {
        guard AXIsProcessTrusted() else { return nil }
        let element = AXUIElementCreateApplication(app.processIdentifier)
        AXUIElementSetMessagingTimeout(element, patience)
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, kAXFocusedWindowAttribute as CFString, &value) == .success,
              let value, CFGetTypeID(value) == AXUIElementGetTypeID() else { return nil }
        return (value as! AXUIElement)
    }

    @MainActor struct WordDestination {
        struct Binding: Sendable {
            let path: String?
            let title: String?
            var reader: WordReader?

            var arguments: [String] {
                (path.map { ["--document", $0] } ?? []) + (title.map { ["--window-title", $0] } ?? [])
            }
        }

        private let app: NSRunningApplication
        private let window: AXUIElement
        let binding: Binding

        func matches(_ other: WordDestination) -> Bool {
            app.processIdentifier == other.app.processIdentifier && CFEqual(window, other.window)
                && binding.path == other.binding.path && binding.title == other.binding.title
        }

        init?(_ app: NSRunningApplication) {
            guard app.bundleIdentifier?.lowercased() == "com.microsoft.word",
                  let window = AccessibilityWindow.focusedWindow(of: app, patience: wordPatience) else { return nil }
            let path = AccessibilityWindow.documentURL(window, patience: wordPatience)?.path
            let title = AccessibilityWindow.title(window, patience: wordPatience).flatMap { $0.isEmpty ? nil : $0 }
            guard path != nil || title?.isEmpty == false else { return nil }
            self.app = app
            self.window = window
            self.binding = Binding(path: path, title: title, reader: WordReader())
        }

        func readAhead(_ binary: URL, _ configuration: URL?) {
            binding.reader?.start(binary, configuration, Binding(path: binding.path, title: binding.title), word: app.processIdentifier)
        }

        func stopReading() { binding.reader?.stop() }

        enum Answer: Sendable {
            case inFront(Binding)
            /// Another app, window or document is in front.
            case elsewhere
            /// Word is in front and too busy to say which document it shows.
            case silent
        }

        var active: Binding? { if case let .inFront(binding) = answer { binding } else { nil } }

        var answer: Answer {
            guard NSWorkspace.shared.frontmostApplication?.processIdentifier == app.processIdentifier else { return .elsewhere }
            let element = AXUIElementCreateApplication(app.processIdentifier)
            let (focused, late) = AccessibilityWindow.ask(element, kAXFocusedWindowAttribute)
            if late { return .silent }
            guard let focused, CFEqual(focused, window) else { return .elsewhere }
            if let path = binding.path {
                let (value, late) = AccessibilityWindow.ask(window, kAXDocumentAttribute)
                if late { return .silent }
                guard AccessibilityWindow.fileURL(value)?.path == path else { return .elsewhere }
            }
            if let title = binding.title {
                let (value, late) = AccessibilityWindow.ask(window, kAXTitleAttribute)
                if late { return .silent }
                guard value as? String == title else { return .elsewhere }
            }
            return .inFront(binding)
        }
    }

    /// What Word says about itself, and whether it was too busy to answer.
    private static func ask(_ element: AXUIElement, _ attribute: String) -> (value: CFTypeRef?, late: Bool) {
        AXUIElementSetMessagingTimeout(element, wordPatience)
        var value: CFTypeRef?
        let result = AXUIElementCopyAttributeValue(element, attribute as CFString, &value)
        return (result == .success ? value : nil, result == .cannotComplete)
    }

    static func documentURL(_ app: NSRunningApplication) -> URL? {
        focusedWindow(of: app).flatMap { documentURL($0) }
    }

    private static func documentURL(_ window: AXUIElement, patience: Float = patience) -> URL? {
        AXUIElementSetMessagingTimeout(window, patience)
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(window, kAXDocumentAttribute as CFString, &value) == .success else { return nil }
        return fileURL(value)
    }

    private static func fileURL(_ value: CFTypeRef?) -> URL? {
        guard let path = value as? String, let url = URL(string: path),
              url.isFileURL, !url.lastPathComponent.isEmpty else { return nil }
        return url.standardizedFileURL
    }

    /// The focused window's title, for apps that do not report a document.
    static func title(_ app: NSRunningApplication) -> String? {
        focusedWindow(of: app).flatMap { title($0) }
    }

    private static func title(_ window: AXUIElement, patience: Float = patience) -> String? {
        AXUIElementSetMessagingTimeout(window, patience)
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
