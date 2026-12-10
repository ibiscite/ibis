import Foundation

struct LibrarySelection: Equatable, Identifiable {
    let file: URL?
    let source: LibrarySource
    var id: ItemRef { source.item }
}

@MainActor
extension PickerStore {
    var librarySelection: LibrarySelection? {
        guard settled, !isDelivering, !choosingLibrary, libraryReady,
              let library = catalog?.libraries.first, let highlight,
              let row = rows.first(where: { $0.id == highlight }) else { return nil }
        let source = LibrarySource(item: row.id, title: row.title,
                                   citeFingerprint: row.cite)
        return LibrarySelection(file: library.file.map(URL.init(fileURLWithPath:)), source: source)
    }
}
