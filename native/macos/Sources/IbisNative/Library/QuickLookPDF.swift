import Quartz

@MainActor
final class QuickLookPDF: NSObject, @preconcurrency QLPreviewPanelDataSource {
    private var files: [URL] = []

    var hasFiles: Bool { !files.isEmpty }

    func setFiles(_ uris: [String]) -> Bool {
        files = uris.compactMap { URL(string: $0) }.filter { $0.isFileURL && FileManager.default.isReadableFile(atPath: $0.path) }
        return hasFiles
    }

    func numberOfPreviewItems(in panel: QLPreviewPanel!) -> Int { files.count }

    func previewPanel(_ panel: QLPreviewPanel!, previewItemAt index: Int) -> (any QLPreviewItem)! {
        files[index] as NSURL
    }
}
