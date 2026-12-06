import AppKit
import SwiftUI

enum AboutVersion {
    static func line(_ info: [String: Any] = Bundle.main.infoDictionary ?? [:]) -> String? {
        guard let version = info["CFBundleShortVersionString"] as? String,
              let build = (info["IbisBuildCommit"] ?? info["CFBundleVersion"]) as? String else { return nil }
        return "\(version) (\(build))"
    }
}

struct AboutView: View {
    let engine: EngineClient
    let icon: NSImage
    let notes: NSAttributedString?
    let copyVersion: () -> Void
    @State private var links: [AboutLink] = []
    @State private var problem: String?

    var body: some View {
        VStack(spacing: 10) {
            Image(nsImage: icon).resizable().frame(width: 72, height: 72).accessibilityHidden(true)
            Text(PickerWords.text(.app)).font(.title2.weight(.semibold))
            if let line = AboutVersion.line() {
                Text(line).foregroundStyle(NativeInk.quietText).textSelection(.enabled)
                Button(PickerWords.text(.copyVersion), action: copyVersion)
            }
            if let problem { Text(problem).foregroundStyle(NativeInk.quietText) }
            HStack(spacing: 16) {
                ForEach(links, id: \.url) { link in
                    if let destination = URL(string: link.url) { Link(link.label, destination: destination) }
                }
            }
            if let notes, let text = try? AttributedString(notes, including: \.appKit) {
                ScrollView { Text(text).frame(maxWidth: .infinity, alignment: .leading) }
                    .frame(height: 160)
            }
        }
        .padding(24)
        .frame(width: 420)
        .task {
            do { links = try await engine.readSettings().aboutLinks }
            catch where !Task.isCancelled { problem = pickerError(error) }
            catch {}
        }
    }
}
