import AppKit
import UniformTypeIdentifiers

/// The native paste representations, offered by a drag without writing to the clipboard.
enum PickerCitationDrag {
    static func provider(_ payload: PickerDragResult) -> NSItemProvider {
        let item = NSItemProvider()
        let representations: [(UTType, String?)] = [
            (.rtf, payload.rtf), (.html, payload.html), (.utf8PlainText, payload.text)
        ]
        for (type, value) in representations {
            guard let value else { continue }
            let bytes = Data(value.utf8)
            item.registerDataRepresentation(forTypeIdentifier: type.identifier, visibility: .all) { completion in
                completion(bytes, nil)
                return nil
            }
        }
        return item
    }
}
