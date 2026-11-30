import AppKit
import SwiftUI

struct LibrarySelection: Equatable {
    let file: URL
    let source: LibrarySource
}

@MainActor
extension PickerStore {
    var librarySelection: LibrarySelection? {
        guard settled, !isDelivering, !choosingLibrary, libraryReady,
              let path = catalog?.library?.file, let highlight,
              let row = rows.first(where: { $0.id == highlight }) else { return nil }
        let source = LibrarySource(item: row.id, title: row.title ?? PickerWords.text(.untitled),
                                   citeFingerprint: row.cite)
        return LibrarySelection(file: URL(fileURLWithPath: path), source: source)
    }
}

@MainActor
final class LibraryWindow: NSWindowController, NSWindowDelegate {
    let selection: LibrarySelection
    private let closed: () -> Void
    private let reader: ReaderWindow?

    init(selection: LibrarySelection, binary: URL, closed: @escaping () -> Void) {
        self.selection = selection
        self.closed = closed
        let assets = ReaderWindow.bundledAssets
        let readerClient = assets.map { _ in ReaderClient(binary: binary, file: selection.file, configuration: nil) }
        let reader = readerClient.flatMap { client in assets.map { ReaderWindow(client: client, assets: $0) } }
        self.reader = reader
        let engine = LibraryEngine(binary: binary, file: selection.file, reader: readerClient)
        let content = NSHostingController(rootView: LibraryView(source: selection.source, engine: engine, reader: reader))
        content.sizingOptions = []
        let window = NSWindow(contentRect: .zero,
                              styleMask: [.titled, .closable, .miniaturizable, .resizable],
                              backing: .buffered, defer: false)
        window.contentViewController = content
        window.title = PickerWords.text(.library)
        window.minSize = NSSize(width: 640, height: 380)
        window.setContentSize(NSSize(width: 920, height: 560))
        window.isReleasedWhenClosed = false
        window.center()
        super.init(window: window)
        window.delegate = self
        reader?.owner = window
    }

    required init?(coder: NSCoder) { nil }

    func windowWillClose(_ notification: Notification) {
        reader?.dismiss()
        window?.contentViewController = nil
        closed()
    }
}
