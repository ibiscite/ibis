import AppKit

/// The app's icon, dragged into the Accessibility list when the app is missing from it.
final class AppIconDrag: NSImageView, NSDraggingSource {
    static let appName = Bundle.main.object(forInfoDictionaryKey: "CFBundleDisplayName") as? String
        ?? Bundle.main.object(forInfoDictionaryKey: "CFBundleName") as? String
        ?? PickerWords.text(.app)

    let appURL: URL

    init(appURL: URL) {
        self.appURL = appURL
        super.init(frame: .zero)
        image = NSWorkspace.shared.icon(forFile: appURL.path)
        // The size Finder's icon view uses, large enough to grab.
        frame.size = NSSize(width: MacLayout.dragIconWidth, height: MacLayout.dragIconWidth)
        imageScaling = .scaleProportionallyUpOrDown
        setAccessibilityLabel(appURL.deletingPathExtension().lastPathComponent)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    /// The guide never takes focus, so the first click starts the drag.
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    override func mouseDown(with event: NSEvent) {
        let item = NSDraggingItem(pasteboardWriter: appURL as NSURL)
        item.setDraggingFrame(bounds, contents: image)
        beginDraggingSession(with: [item], event: event, source: self)
    }

    func draggingSession(_ session: NSDraggingSession, sourceOperationMaskFor context: NSDraggingContext) -> NSDragOperation {
        context == .outsideApplication ? .copy : []
    }
}
