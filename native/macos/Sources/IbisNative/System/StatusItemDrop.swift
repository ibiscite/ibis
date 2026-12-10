import AppKit

@MainActor
final class StatusItemDrop: NSView {
    enum Content: Equatable {
        case library(URL)
        case pdf(URL)
        case text(String)

        static func file(_ url: URL) -> Self? {
            guard url.isFileURL else { return nil }
            let url = url.standardizedFileURL
            if url.hasDirectoryPath { return .library(url) }
            switch url.pathExtension.lowercased() {
            case "bib", "bibtex", "csljson", "json", "ris", "xml", "enlx", "enw": return .library(url)
            case "pdf": return .pdf(url)
            default: return nil
            }
        }

        init?(pasteboard: NSPasteboard) {
            if let files = pasteboard.readObjects(forClasses: [NSURL.self],
                                                  options: [.urlReadingFileURLsOnly: true]) as? [URL],
               !files.isEmpty {
                guard files.count == 1, let file = Self.file(files[0]) else { return nil }
                self = file
            } else {
                guard let text = pasteboard.string(forType: .string), let query = SystemPickerLink.clean(text) else {
                    return nil
                }
                self = .text(query)
            }
        }
    }

    private weak var button: NSStatusBarButton?
    private let drop: (Content) -> Bool

    init(button: NSStatusBarButton, drop: @escaping (Content) -> Bool) {
        self.button = button
        self.drop = drop
        super.init(frame: button.bounds)
        autoresizingMask = [.width, .height]
        registerForDraggedTypes([.fileURL, .string])
        setAccessibilityElement(false)
        button.addSubview(self)
    }

    required init?(coder: NSCoder) { nil }

    // Leave mouse clicks, keyboard use and accessibility with the status
    // button. This view participates only when AppKit is routing a drag.
    override func hitTest(_ point: NSPoint) -> NSView? {
        switch NSApp.currentEvent?.type {
        case .leftMouseDown, .leftMouseUp, .rightMouseDown, .rightMouseUp, .otherMouseDown, .otherMouseUp: return nil
        default: return super.hitTest(point)
        }
    }

    override func draggingEntered(_ sender: any NSDraggingInfo) -> NSDragOperation {
        let accepts = Content(pasteboard: sender.draggingPasteboard) != nil
        button?.highlight(accepts)
        return accepts ? .copy : []
    }

    override func draggingExited(_ sender: (any NSDraggingInfo)?) { button?.highlight(false) }
    override func draggingEnded(_ sender: any NSDraggingInfo) { button?.highlight(false) }

    override func performDragOperation(_ sender: any NSDraggingInfo) -> Bool {
        button?.highlight(false)
        guard let content = Content(pasteboard: sender.draggingPasteboard) else { return false }
        return drop(content)
    }
}
