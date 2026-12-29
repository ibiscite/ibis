import SwiftUI

    enum ReviewAnchor: Hashable {
        case format, formatDisclosure, citation, actions, glyph, query, rowIcon, rowTitle, selectedRow, results, status
        case delivery, systemButton, additionSave, searchChrome, footerChrome, emptyBody, resultsContent, flagMark, documentCheck
        case referenceRow(ItemRef), noticeAction(PickerCommand), trailingRowAction
        case citationQuote, citationText, citationDisclosure, referenceTitle(ItemRef), referenceActions(ItemRef)
        case recoveryAction(String)
        case addedMark(ItemRef), systemSelection, sidebarIcon(String)
        /// A part the review shots measure against the picker's columns.
        case measure(String)
    }

enum PickerArt {
    private static let images: [String: NSImage] = {
        guard let folder = Bundle.main.resourceURL?.appendingPathComponent("macos-picker"),
              let urls = try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)
        else { return [:] }
        return Dictionary(uniqueKeysWithValues: urls.compactMap { url in
            guard url.pathExtension == "pdf", let image = NSImage(contentsOf: url) else { return nil }
            return (url.deletingPathExtension().lastPathComponent, image)
        })
    }()

    static func image(_ name: String, in scheme: ColorScheme) -> NSImage? {
        images[scheme == .dark ? name + "-dark" : name]
    }
}

struct AnchorFrames: PreferenceKey {
    static let defaultValue: [ReviewAnchor: CGRect] = [:]
    static func reduce(value: inout [ReviewAnchor: CGRect], nextValue: () -> [ReviewAnchor: CGRect]) {
        value.merge(nextValue()) { $1 }
    }
}

extension View {
    /// Records where a control sits, so its native menu opens at it.
    /// Unrecorded, it adds nothing: no geometry reader waits on the view.
    @ViewBuilder func anchor(_ anchor: ReviewAnchor, if recorded: Bool = true) -> some View {
        if recorded {
            background(GeometryReader { geometry in
                Color.clear.preference(key: AnchorFrames.self, value: [anchor: geometry.frame(in: .global)])
            })
        } else {
            self
        }
    }

}
extension Accent {
    func pickerColor(_ contrast: ColorSchemeContrast) -> Color? {
        self == .ibis && contrast != .increased ? .ibisScarlet : nil
    }
}
