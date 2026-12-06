import AppKit

/// The native menu tracks pointer and keyboard highlights alike.
@MainActor
final class PickerFormatMenu: NSObject, NSMenuDelegate {
    let menu = NSMenu()
    private let revision: UInt64?
    private weak var store: PickerStore?
    private var formats: [NSMenuItem: String] = [:]
    private var submenus: [PickerFormatMenu] = []
    private let preview = NSTextField(wrappingLabelWithString: PickerWords.text(.formatPreview))
    private var highlighted: String?
    private var timer: Timer?
    private var pending = false

    init(revision: UInt64?, store: PickerStore) {
        self.revision = revision
        self.store = store
        super.init()
        guard revision != nil else { return }
        preview.font = .menuFont(ofSize: NSFont.smallSystemFontSize)
        preview.textColor = .secondaryLabelColor
        preview.maximumNumberOfLines = 3
        preview.lineBreakMode = .byTruncatingTail
        let row = NSView(frame: NSRect(x: 0, y: 0, width: 308, height: 58))
        preview.frame = row.bounds.insetBy(dx: 16, dy: 5)
        preview.autoresizingMask = [.width, .height]
        row.addSubview(preview)
        let item = NSMenuItem()
        item.isEnabled = false
        item.view = row
        menu.addItem(item)
        menu.delegate = self
    }

    func add(_ item: NSMenuItem, format: String) {
        formats[item] = format
        menu.addItem(item)
    }

    func add(_ submenu: PickerFormatMenu, title: String) {
        let item = NSMenuItem(title: title, action: nil, keyEquivalent: "")
        item.submenu = submenu.menu
        submenus.append(submenu)
        menu.addItem(item)
    }

    func menu(_ menu: NSMenu, willHighlight item: NSMenuItem?) {
        let next = item.flatMap { formats[$0] }
        guard next != highlighted else { return }
        highlighted = next
        preview.stringValue = PickerWords.text(.formatPreview)
        schedule()
    }

    func menuDidClose(_ menu: NSMenu) {
        highlighted = nil
        timer?.invalidate()
        preview.stringValue = PickerWords.text(.formatPreview)
        preview.stringValue = PickerWords.text(.formatPreview)
    }

    private func schedule() {
        timer?.invalidate()
        guard highlighted != nil, !pending else { return }
        let timer = Timer(timeInterval: 0.09, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated { self?.readPreview() }
        }
        self.timer = timer
        RunLoop.main.add(timer, forMode: .eventTracking)
    }

    private func readPreview() {
        guard let store, store.settled, let id = highlighted, let revision, store.state?.revision == revision else {
            return
        }
        pending = true
        store.previewFormat(PickerFormatPreviewRequest(id: id, revision: revision)) { [weak self] text in
            // A synchronous NSMenu pop-up is still tracking when the engine replies.
            RunLoop.main.perform(inModes: [.eventTracking, .default]) {
                MainActor.assumeIsolated {
                    guard let self else { return }
                    self.pending = false
                    if self.highlighted == id, self.store?.state?.revision == revision {
                        self.preview.stringValue = text ?? PickerWords.text(.formatPreviewUnavailable)
                    } else {
                        self.schedule()
                    }
                }
            }
        }
    }
}
