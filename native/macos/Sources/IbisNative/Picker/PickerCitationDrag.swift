import AppKit
import UniformTypeIdentifiers

/// The native paste representations, offered by a drag without writing to the clipboard.
struct PickerCitationDrag: Sendable {
    let text: String
    let html: String?
    let rtf: String?

    func provider() -> NSItemProvider {
        Self.provider(html: html != nil, rtf: rtf != nil) { self }
    }

    static func provider(html: Bool, rtf: Bool, load: @escaping @Sendable () async throws -> Self) -> NSItemProvider {
        let item = NSItemProvider()
        let types: [UTType] = (rtf ? [.rtf] : []) + (html ? [.html] : []) + [.utf8PlainText]
        for type in types {
            item.registerDataRepresentation(forTypeIdentifier: type.identifier, visibility: .all) { completion in
                let progress = Progress(totalUnitCount: 1)
                let task = Task {
                    do {
                        let citation = try await load()
                        try Task.checkCancellation()
                        let value = switch type {
                        case .rtf: citation.rtf
                        case .html: citation.html
                        default: citation.text
                        }
                        guard let value else { throw CocoaError(.fileReadUnknown) }
                        completion(Data(value.utf8), nil)
                    } catch {
                        completion(nil, error)
                    }
                    progress.completedUnitCount = 1
                }
                progress.cancellationHandler = { task.cancel() }
                return progress
            }
        }
        return item
    }
}
