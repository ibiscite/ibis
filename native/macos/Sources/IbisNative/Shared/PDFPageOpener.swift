import AppKit
import ApplicationServices

/// Opens a local PDF in the person's PDF app at the page the engine chose.
/// Preview and Skim have no page argument, so after the file opens Ibis uses their own
/// Go to Page command (Option-Command-G). Other apps open the file at its first page.
enum PDFPageOpener {
    private static let goToPageApps: Set<String> = ["com.apple.Preview", "net.sourceforge.skim-app.skim"]

    @MainActor
    static func open(_ uri: String, page: UInt64?) -> Bool {
        guard let url = URL(string: uri) else { return false }
        guard let page, page > 1, url.isFileURL,
              let app = NSWorkspace.shared.urlForApplication(toOpen: url),
              let bundle = Bundle(url: app)?.bundleIdentifier, goToPageApps.contains(bundle),
              AXIsProcessTrusted()
        else { return NSWorkspace.shared.open(url) }
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.activates = true
        NSWorkspace.shared.open([url], withApplicationAt: app, configuration: configuration) { running, error in
            guard let running, error == nil else { return }
            Task { @MainActor in await goTo(page: page, in: running) }
        }
        return true
    }

    /// Waits up to three seconds for the document window, then asks the app to go to the page.
    @MainActor
    private static func goTo(page: UInt64, in app: NSRunningApplication) async {
        let element = AXUIElementCreateApplication(app.processIdentifier)
        for _ in 0..<30 {
            var window: CFTypeRef?
            if app.isActive,
               AXUIElementCopyAttributeValue(element, kAXFocusedWindowAttribute as CFString, &window) == .success {
                try? await Task.sleep(for: .milliseconds(200))
                press(5, flags: [.maskCommand, .maskAlternate], to: app.processIdentifier)
                try? await Task.sleep(for: .milliseconds(250))
                type(String(page), to: app.processIdentifier)
                press(36, flags: [], to: app.processIdentifier)
                return
            }
            try? await Task.sleep(for: .milliseconds(100))
        }
    }

    private static func press(_ code: CGKeyCode, flags: CGEventFlags, to pid: pid_t) {
        for down in [true, false] {
            guard let event = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down) else { return }
            event.flags = flags
            event.postToPid(pid)
        }
    }

    private static func type(_ text: String, to pid: pid_t) {
        for character in text.utf16 {
            for down in [true, false] {
                guard let event = CGEvent(keyboardEventSource: nil, virtualKey: 0, keyDown: down) else { return }
                event.keyboardSetUnicodeString(stringLength: 1, unicodeString: [character])
                event.postToPid(pid)
            }
        }
    }
}
