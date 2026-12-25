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

extension NSSavePanel {
    /// Offers `filename`, which ends in `ext`. A type that no app on this Mac declares is left
    /// out: the panel would add its ending again, as in CITATION.cff.cff.
    func offer(_ filename: String, ext: String?) {
        nameFieldStringValue = filename
        if let ext, let type = UTType(filenameExtension: ext), type.isDeclared { allowedContentTypes = [type] }
    }
}
