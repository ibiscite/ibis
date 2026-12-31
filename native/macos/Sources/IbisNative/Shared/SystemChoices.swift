import AppKit
import UniformTypeIdentifiers

extension Appearance {
    /// The system's own appearance for the choice; none follows the system.
    var native: NSAppearance? {
        switch self {
        case .system: nil
        case .dark: NSAppearance(named: .darkAqua)
        case .light: NSAppearance(named: .aqua)
        }
    }
}

extension UTType {
    /// Several apps can declare different types for the same extension, notably .bib.
    /// The open panel needs every matching file type, including dynamic ones.
    static func fileTypes(for extensions: [String]) -> [UTType] {
        extensions.flatMap { types(tag: $0, tagClass: .filenameExtension, conformingTo: .data) }
    }
}

extension NSSavePanel {
    /// Offers `filename`, which ends in `ext`. A type that no app on this Mac declares is left
    /// out: the panel would add its ending again, as in CITATION.cff.cff.
    func offer(_ filename: String, ext: String?) {
        nameFieldStringValue = filename
        if let ext, let type = UTType(filenameExtension: ext), type.isDeclared { allowedContentTypes = [type] }
    }
}

/// Remember what existed when the name was submitted, before the panel asks to replace it.
@MainActor
final class SaveConfirmation: NSObject, NSOpenSavePanelDelegate {
    private let replace: Bool
    private var original: URL?
    private var identity: NSObject?

    init(replace: Bool = true) {
        self.replace = replace
    }

    func panel(_ sender: Any, userEnteredFilename filename: String, confirmed okFlag: Bool) -> String? {
        original = nil
        if okFlag, let panel = sender as? NSSavePanel, let directory = panel.directoryURL {
            let url = directory.appendingPathComponent(filename)
            // Returning nil keeps the name editable before AppKit offers Replace.
            if !replace {
                guard FileManager.default.fileExists(atPath: url.path) else { return filename }
                panel.message = CocoaError(.fileWriteFileExists, userInfo: [NSFilePathErrorKey: url.path]).localizedDescription
                return nil
            }
            original = url
            identity = fileID(url)
        }
        return filename
    }

    private func fileID(_ url: URL) -> NSObject? {
        guard let values = try? url.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey, .fileResourceIdentifierKey]),
              values.isRegularFile == true, values.isSymbolicLink != true,
              let id = values.fileResourceIdentifier else { return nil }
        return id as? NSObject
    }

    func confirmed(_ url: URL) -> Bool {
        guard let original, let identity else { return false }
        return original.standardizedFileURL == url.standardizedFileURL && identity == fileID(url)
    }
}
