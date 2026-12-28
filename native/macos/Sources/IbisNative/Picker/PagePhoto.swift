import AppKit
import CIbisNative
import ImageIO

private final class PagePhotoView: NSScrollView {
    @objc func zoom(_ button: NSButton) {
        magnification = min(maxMagnification, max(minMagnification, magnification * (button.tag > 0 ? 1.5 : 1 / 1.5)))
    }

    func zoomButton(inward: Bool) -> NSButton {
        let title = PickerWords.text(inward ? .previewZoomIn : .previewZoomOut)
        let button = NSButton(title: title, target: self, action: #selector(zoom(_:)))
        button.image = NSImage(systemSymbolName: inward ? "plus.magnifyingglass" : "minus.magnifyingglass",
                               accessibilityDescription: title)
        if button.image != nil { button.imagePosition = .imageOnly }
        button.toolTip = title
        button.tag = inward ? 1 : -1
        button.keyEquivalent = inward ? "=" : "-"
        button.keyEquivalentModifierMask = .command
        return button
    }
}

enum PagePhoto {
    /// Apply the camera orientation before both Vision and the review see it.
    static func load(_ url: URL) async throws -> CGImage {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        guard url.isFileURL, let size = try url.resourceValues(forKeys: [.fileSizeKey]).fileSize,
              size > 0, size <= 64 * 1024 * 1024,
              let source = CGImageSourceCreateWithURL(url as CFURL, nil),
              let image = CGImageSourceCreateThumbnailAtIndex(source, 0, [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceCreateThumbnailWithTransform: true,
                kCGImageSourceThumbnailMaxPixelSize: 4096
              ] as CFDictionary) else { throw CocoaError(.fileReadCorruptFile) }
        return image
    }

    @MainActor
    static func words(_ text: String, page: String? = nil) -> String {
        let prefix = page == nil ? nil : PickerWords.text(.photoPrefix)
        var bytes = [UInt8](repeating: 0, count: text.utf8.count + (prefix?.utf8.count ?? 0) + 96)
        let count = withUtf8(text) { input in
            withUtf8(page) { label in
                withUtf8(prefix) { ibis_native_page_photo(input, label, $0, &bytes, bytes.count) }
            }
        }
        return String(decoding: bytes.prefix(count), as: UTF8.self)
    }

    @MainActor
    static func review(_ image: CGImage, text: String, in panel: NSWindow, copy: (String) -> Bool) async {
        let photo = PagePhotoView(frame: NSRect(x: 0, y: 0, width: 240, height: 300))
        let view = NSImageView(frame: photo.bounds)
        view.image = NSImage(cgImage: image, size: .zero)
        view.imageScaling = .scaleProportionallyUpOrDown
        photo.documentView = view
        photo.allowsMagnification = true
        photo.minMagnification = 1
        photo.maxMagnification = 10
        photo.hasVerticalScroller = true
        photo.hasHorizontalScroller = true
        photo.autohidesScrollers = true

        let scroll = NSTextView.scrollableTextView()
        let editor = scroll.documentView as! NSTextView
        editor.isRichText = false
        editor.allowsUndo = true
        editor.isAutomaticSpellingCorrectionEnabled = false
        editor.isAutomaticQuoteSubstitutionEnabled = false
        editor.isAutomaticDashSubstitutionEnabled = false
        editor.isAutomaticTextReplacementEnabled = false
        editor.font = .systemFont(ofSize: NSFont.systemFontSize)
        editor.string = text
        editor.setAccessibilityLabel(PickerWords.text(.photoCheck))
        let row = NSStackView(views: [photo, scroll])
        for (control, width) in [(photo, 240.0), (scroll, 300.0)] {
            control.translatesAutoresizingMaskIntoConstraints = false
            control.widthAnchor.constraint(equalToConstant: width).isActive = true
            control.heightAnchor.constraint(equalToConstant: 300).isActive = true
        }
        let label = PickerWords.text(.photoPage)
        let page = NSTextField(string: words(text))
        page.setAccessibilityLabel(label)
        page.widthAnchor.constraint(equalToConstant: 100).isActive = true
        let fields = NSStackView(views: [photo.zoomButton(inward: false), photo.zoomButton(inward: true),
                                         NSTextField(labelWithString: label), page])
        let stack = NSStackView(views: [fields, row])
        stack.orientation = .vertical
        stack.frame.size = stack.fittingSize

        let alert = NSAlert()
        alert.messageText = PickerWords.text(.readPagePhoto)
        alert.informativeText = PickerWords.text(.photoCheck)
        alert.accessoryView = stack
        alert.addButton(withTitle: PickerWords.text(.photoCopy))
        alert.addButton(withTitle: PickerWords.text(.cancel)).keyEquivalent = "\u{1b}"
        alert.window.initialFirstResponder = page
        while !Task.isCancelled, panel.isVisible {
            let sheet = alert.window
            let response = await withTaskCancellationHandler {
                await alert.beginSheetModal(for: panel)
            } onCancel: {
                Task { @MainActor in
                    if sheet.sheetParent === panel { panel.endSheet(sheet, returnCode: .cancel) }
                }
            }
            guard response == .alertFirstButtonReturn, !Task.isCancelled, panel.isVisible else { return }
            let edited = editor.string
            guard editor.selectedRanges.count == 1, let range = Range(editor.selectedRange(), in: edited) else {
                alert.informativeText = PickerWords.text(.photoInvalid)
                continue
            }
            let quote = words(String(edited[range]), page: page.stringValue)
            if !quote.isEmpty, copy(quote) { return }
            alert.informativeText = PickerWords.text(quote.isEmpty ? .photoInvalid : .requestFailed)
        }
    }
}
