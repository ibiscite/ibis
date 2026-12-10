import AppKit

@MainActor
final class FileSharingPicker {
    private var picker: NSSharingServicePicker?

    func show(_ file: URL, relativeTo rect: CGRect, of view: NSView) {
        let picker = NSSharingServicePicker(items: [file])
        self.picker = picker
        picker.show(relativeTo: rect, of: view, preferredEdge: .minY)
    }

    static func copy(_ file: URL, to pasteboard: NSPasteboard = .general) -> Bool {
        pasteboard.clearContents()
        return pasteboard.writeObjects([file as NSURL])
    }
}
