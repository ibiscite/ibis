import AppKit
import SwiftUI

struct PermissionCard: View {
    static let appName = Bundle.main.object(forInfoDictionaryKey: "CFBundleDisplayName") as? String
        ?? Bundle.main.object(forInfoDictionaryKey: "CFBundleName") as? String
        ?? PickerWords.text(.app)
    var appURL = Bundle.main.bundleURL
    var reveal: (URL) -> Void = { NSWorkspace.shared.activateFileViewerSelecting([$0]) }
    let close: () -> Void

    static func makePanel(appURL: URL = Bundle.main.bundleURL, close: @escaping () -> Void) -> (window: NSPanel, naturalSize: NSSize) {
        let host = NSHostingView(rootView: PermissionCard(appURL: appURL, close: close))
        host.safeAreaRegions = []
        let size = host.fittingSize
        let panel = NSPanel(contentRect: NSRect(origin: .zero, size: size),
                            styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        panel.isFloatingPanel = true
        panel.level = .floating
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.hidesOnDeactivate = false
        panel.isMovableByWindowBackground = true
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        panel.contentView = SystemGlass(content: host, corner: 22)
        panel.setAccessibilityLabel(PickerWords.text(.accessTitle, PermissionCard.appName))
        return (panel, size)
    }

    var appFile: String { appURL.lastPathComponent }

    var displayFolderPath: String {
        let path = appURL.deletingLastPathComponent().path
        // Keep the slash-separated components in left-to-right order while each
        // folder name follows its own writing direction.
        let components = path.unicodeScalars.split(separator: "/", omittingEmptySubsequences: false)
            .map { $0.isEmpty ? "" : "\u{2068}\(String($0))\u{2069}" }
        return "\u{2066}\(components.joined(separator: "/"))\u{2069}"
    }

    var body: some View {
        let path = displayFolderPath
        let grid = PickerGrid(s: 1)
        VStack(alignment: .leading, spacing: 10) {
            Text(PickerWords.text(.accessTitle, Self.appName))
                .pickerText(.panelTitle, grid)
                .padding(.trailing, 20)
            Text(PickerWords.text(.accessAdd, appFile))
                .pickerText(.body, grid)
            Text(verbatim: path)
                .pickerText(.quiet, grid)
                .monospaced()
                .lineLimit(2)
                .truncationMode(.middle)
                .help(path)
            Button(PickerWords.text(.showInFinder), action: showAppInFinder)
                .buttonStyle(.bordered)
            Text(PickerWords.text(.accessWait, Self.appName))
                .pickerText(.quiet, grid)
        }
        .fixedSize(horizontal: false, vertical: true)
        .frame(width: 252, alignment: .leading)
        .padding(.horizontal, 16)
        .padding(.vertical, 18)
        .overlay(alignment: .topTrailing) {
            Button(action: close) { Image(systemName: "xmark") }
                .buttonStyle(.borderless)
                .controlSize(.small)
                .padding(10)
                .keyboardShortcut(.cancelAction)
                .accessibilityLabel(PickerWords.text(.closeWindow))
        }
    }

    func showAppInFinder() { reveal(appURL) }
}
