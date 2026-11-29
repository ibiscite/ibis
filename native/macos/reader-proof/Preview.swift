import AppKit
import Foundation
import SwiftUI
import WebKit

private struct Catalog: Decodable {
    let generation: String
    let entries: [Attachment]
    struct Attachment: Decodable {
        let attachment: String
        let title: String?
        let pages: UInt32
        let matches: [Passage]
    }
    struct Passage: Decodable {
        let pdf_page: UInt32?
        let cite_page: String?
        let text: String
    }
}

private struct PageRequest: Encodable, Sendable {
    let attachment: String
    let generation: String
    let load: UInt64
    let page: UInt32
}

private struct PageHeader: Codable, Sendable {
    let generation: String
    let load: UInt64
    let page: UInt32
    let total_pages: UInt32
    let cite_page: String?
    let bytes: Int
}

private enum ProofError: Error {
    case invalid
}

private struct Broker: Sendable {
    let executable: URL
    let extractor: String
    let library: String
    let key: String
    let query: String

    func catalog() throws -> Catalog {
        let pipe = Pipe()
        let process = Process()
        process.executableURL = executable
        process.arguments = ["catalog", extractor, library, key, query]
        process.standardOutput = pipe
        process.standardError = FileHandle.nullDevice
        try process.run()
        let reply = pipe.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        guard process.terminationStatus == 0 else { throw ProofError.invalid }
        return try JSONDecoder().decode(Catalog.self, from: reply)
    }

    func page(_ request: PageRequest, cancellation: Pipe) throws -> (PageHeader, Data) {
        let output = Pipe()
        let process = Process()
        process.executableURL = executable
        process.arguments = ["page", extractor, library, key, query]
        process.standardInput = cancellation
        process.standardOutput = output
        process.standardError = FileHandle.nullDevice
        let input = cancellation.fileHandleForWriting
        try input.write(contentsOf: JSONEncoder().encode(request) + Data([10]))
        try process.run()
        defer {
            try? input.close()
            try? output.fileHandleForReading.close()
            process.waitUntilExit()
        }
        let stream = output.fileHandleForReading
        var metadata = Data()
        while metadata.count < 4096 {
            guard let byte = try stream.read(upToCount: 1), !byte.isEmpty else { throw ProofError.invalid }
            if byte == Data([10]) { break }
            metadata.append(byte)
        }
        let header = try JSONDecoder().decode(PageHeader.self, from: metadata)
        guard header.generation == request.generation, header.load == request.load, header.page == request.page,
              header.page <= header.total_pages, (1...256 * 1024 * 1024).contains(header.bytes) else { throw ProofError.invalid }
        var bytes = Data()
        while bytes.count < header.bytes {
            guard let next = try stream.read(upToCount: min(header.bytes - bytes.count, 128 * 1024)),
                  !next.isEmpty else { throw ProofError.invalid }
            bytes.append(next)
        }
        return (header, bytes)
    }
}

@MainActor
private final class LocalPage: NSObject, WKURLSchemeHandler {
    static let origin = "ibis-reader://preview"
    static let url = URL(string: origin + "/index.html")!
    static let workerPolicy = "default-src 'none'; script-src ibis-reader://preview; connect-src 'none'; worker-src 'none'"
    static let policy = "default-src 'none'; script-src ibis-reader://preview; worker-src ibis-reader://preview; style-src ibis-reader://preview 'unsafe-inline'; connect-src ibis-reader://preview/page.json ibis-reader://preview/attachment; img-src blob: data:; font-src blob: data:; base-uri 'none'; form-action 'none'"

    let assets: URL
    let page: PageHeader
    let data: Data

    init(assets: URL, page: PageHeader, data: Data) {
        self.assets = assets
        self.page = page
        self.data = data
    }

    func webView(_ webView: WKWebView, start task: any WKURLSchemeTask) {
        guard let url = task.request.url, url.scheme == "ibis-reader", url.host == "preview",
              url.query == nil, url.fragment == nil, task.request.httpMethod == "GET" else {
            task.didFailWithError(URLError(.resourceUnavailable))
            return
        }
        do {
            let bytes: Data
            let mime: String
            switch url.path {
            case "/index.html", "/reader.css", "/reader.mjs", "/worker.mjs", "/pdf.mjs":
                bytes = try Data(contentsOf: assets.appendingPathComponent(url.lastPathComponent))
                mime = url.pathExtension == "html" ? "text/html" : url.pathExtension == "css" ? "text/css" : "text/javascript"
            case "/page.json":
                bytes = try JSONEncoder().encode(page)
                mime = "application/json"
            case "/attachment":
                bytes = data
                mime = "application/octet-stream"
            default:
                throw ProofError.invalid
            }
            let policy = url.path == "/worker.mjs" ? Self.workerPolicy : Self.policy
            let headers = ["Content-Type": mime, "Content-Security-Policy": policy,
                           "Access-Control-Allow-Origin": "*", "Cache-Control": "no-store"]
            guard let response = HTTPURLResponse(url: url, statusCode: 200, httpVersion: nil, headerFields: headers) else {
                throw ProofError.invalid
            }
            task.didReceive(response)
            task.didReceive(bytes)
            task.didFinish()
        } catch {
            task.didFailWithError(URLError(.resourceUnavailable))
        }
    }

    func webView(_ webView: WKWebView, stop task: any WKURLSchemeTask) {}
}

@MainActor
private final class Preview: NSObject, ObservableObject, NSWindowDelegate, WKNavigationDelegate, WKScriptMessageHandler {
    private let broker: Broker
    private let assets: URL
    private let window: NSWindow
    private let title = NSTextField(labelWithString: "")
    private let status = NSTextField(labelWithString: "")
    private let fit = NSPopUpButton(frame: .zero, pullsDown: false)
    private let container = NSView()
    private var web: WKWebView?
    private var input: FileHandle?
    private var load: UInt64 = 0
    private var paintDeadline: Task<Void, Never>?
    weak var owner: NSWindow?
    var onEvidence: ((UInt32, Bool, Int, String) -> Void)?
    var onFailure: (() -> Void)?

    init(broker: Broker, assets: URL) {
        self.broker = broker
        self.assets = assets
        window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 640, height: 680),
                          styleMask: [.titled, .closable, .resizable], backing: .buffered, defer: false)
        super.init()
        window.title = "PDF Preview"
        window.delegate = self
        window.isReleasedWhenClosed = false
        window.collectionBehavior.insert(.fullScreenPrimary)
        window.contentMinSize = NSSize(width: 380, height: 260)
        title.font = .systemFont(ofSize: 14, weight: .semibold)
        title.lineBreakMode = .byTruncatingTail
        status.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        status.textColor = .secondaryLabelColor
        status.lineBreakMode = .byTruncatingTail
        let labels = NSStackView(views: [title, status])
        labels.orientation = .vertical
        labels.alignment = .leading
        labels.spacing = 3
        labels.setContentHuggingPriority(.defaultLow, for: .horizontal)
        fit.addItems(withTitles: ["Fit Page", "Fit Width"])
        fit.setAccessibilityLabel("Page size")
        fit.target = self
        fit.action = #selector(updateFit)
        fit.isEnabled = false
        fit.setContentHuggingPriority(.required, for: .horizontal)
        let header = NSStackView(views: [labels, fit])
        header.orientation = .horizontal
        header.alignment = .centerY
        header.spacing = 12
        header.edgeInsets = NSEdgeInsets(top: 10, left: 15, bottom: 10, right: 15)
        let divider = NSBox()
        divider.boxType = .separator
        let stack = NSStackView(views: [header, divider, container])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 0
        window.contentView = stack
        for view in [header, divider, container] {
            view.widthAnchor.constraint(equalTo: stack.widthAnchor).isActive = true
        }
        header.setContentHuggingPriority(.required, for: .vertical)
        window.setContentSize(NSSize(width: 640, height: 680))
        window.center()
    }

    func show(attachment: String, generation: String, page: UInt32,
              source: String, passive: Bool = false) {
        invalidate()
        title.stringValue = source
        let request = PageRequest(attachment: attachment, generation: generation, load: load, page: page)
        let pipe = Pipe()
        input = pipe.fileHandleForWriting
        status.stringValue = "Opening PDF page \(page)…"
        if passive {
            window.orderFrontRegardless()
        } else {
            placeBesideLibrary()
            window.makeKeyAndOrderFront(nil)
        }
        paintDeadline = Task { [weak self] in
            try? await Task.sleep(for: .seconds(15))
            guard !Task.isCancelled, let self, self.load == request.load else { return }
            fail("This PDF page took too long to open.")
        }
        Task {
            let broker = self.broker
            let result = await Task.detached { Result { try broker.page(request, cancellation: pipe) } }.value
            guard load == request.load else { return }
            input = nil
            switch result {
            case let .success((header, data)):
                render(header, data)
            case .failure:
                fail("This PDF page could not be opened.")
            }
        }
    }

    private func placeBesideLibrary() {
        guard !window.isVisible, let owner, let screen = owner.screen else { return }
        let bounds = screen.visibleFrame
        let gap: CGFloat = 14
        let right = owner.frame.maxX + gap
        let left = owner.frame.minX - window.frame.width - gap
        let x = right + window.frame.width <= bounds.maxX ? right : left
        if x >= bounds.minX {
            window.setFrameOrigin(NSPoint(x: x, y: max(bounds.minY, owner.frame.maxY - window.frame.height)))
        }
    }

    private func fail(_ message: String) {
        invalidate()
        status.stringValue = message
        onFailure?()
    }

    func invalidate() {
        load += 1
        paintDeadline?.cancel()
        paintDeadline = nil
        fit.isEnabled = false
        try? input?.close()
        input = nil
        if let web {
            web.configuration.userContentController.removeScriptMessageHandler(forName: "readerEvidence")
            web.removeFromSuperview()
            self.web = nil
            web.evaluateJavaScript("globalThis.stopPreview?.()") { _, _ in web.stopLoading() }
        }
        status.stringValue = "Choose Preview Page in Library"
    }

    func windowWillClose(_ notification: Notification) {
        invalidate()
        owner?.makeKey()
    }

    func windowDidMiniaturize(_ notification: Notification) { invalidate() }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        guard webView === web else { return }
        fail("The PDF preview stopped.")
    }

    func endProof() { window.close() }

    @objc private func updateFit() {
        let width = fit.indexOfSelectedItem == 1
        web?.evaluateJavaScript("document.documentElement.classList.toggle('fit-width', \(width))")
    }

    private func render(_ header: PageHeader, _ data: Data) {
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        config.setURLSchemeHandler(LocalPage(assets: assets, page: header, data: data), forURLScheme: "ibis-reader")
        config.userContentController.add(self, name: "readerEvidence")
        let web = WKWebView(frame: container.bounds, configuration: config)
        web.autoresizingMask = [.width, .height]
        web.navigationDelegate = self
        container.addSubview(web)
        self.web = web
        let label = header.cite_page.map { "  ·  Printed page \($0)" } ?? ""
        status.stringValue = "PDF page \(header.page) of \(header.total_pages)\(label)"
        web.load(URLRequest(url: LocalPage.url))
    }

    func webView(_ webView: WKWebView, decidePolicyFor navigationAction: WKNavigationAction,
                 decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        decisionHandler(navigationAction.request.url == LocalPage.url && navigationAction.targetFrame?.isMainFrame == true
                        ? .allow : .cancel)
    }

    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        guard message.webView === web, message.frameInfo.isMainFrame,
              let evidence = message.body as? [String: Any] else { return }
        if evidence["failed"] as? Bool == true {
            print("reader failed \(evidence["step"] ?? "unknown")")
            fflush(stdout)
            fail("This PDF page could not be rendered.")
        } else if evidence["load"] as? UInt64 == load, let page = evidence["page"] as? UInt32,
                  let ink = evidence["hasInk"] as? Bool, let textItems = evidence["textItems"] as? Int,
                  let text = evidence["text"] as? String {
            paintDeadline?.cancel()
            paintDeadline = nil
            fit.isEnabled = true
            updateFit()
            print("reader load=\(load) page=\(page) ink=\(ink) text-items=\(textItems) worker-fetch=refused worker-wasm=refused window=\(window.windowNumber)")
            fflush(stdout)
            onEvidence?(page, ink, textItems, text)
        }
    }
}

private struct Choice: Identifiable {
    let id: String
    let attachment: String
    let page: UInt32
    let text: String
}

private struct LibraryProof: View {
    let catalog: Catalog
    let source: String
    @ObservedObject var preview: Preview
    @State private var selection: String?

    var choices: [Choice] {
        catalog.entries.flatMap { attachment in
            if attachment.matches.isEmpty {
                return [Choice(id: attachment.attachment, attachment: attachment.attachment, page: 1,
                               text: attachment.title.map { "\($0) · Page 1" } ?? "PDF page 1")]
            }
            return attachment.matches.enumerated().compactMap { index, match in
                guard let page = match.pdf_page else { return nil }
                return Choice(id: "\(attachment.attachment).\(index)", attachment: attachment.attachment,
                              page: page, text: match.text)
            }
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(source)
                .font(.headline)
                .padding(14)
            List(choices, selection: $selection) { item in
                Text(item.text)
                    .padding(.vertical, 5)
                    .tag(item.id)
            }
            Button {
                if let item = choices.first(where: { $0.id == selection }) {
                    preview.show(attachment: item.attachment, generation: catalog.generation,
                                 page: item.page, source: source)
                }
            } label: {
                Label("Preview Page", systemImage: "doc.text.magnifyingglass")
            }
            .keyboardShortcut(.defaultAction)
            .disabled(selection == nil)
            .padding(14)
        }
        .onChange(of: selection) { preview.invalidate() }
    }
}

@main
private struct Main {
    @MainActor static func main() throws {
        let args = Array(CommandLine.arguments.dropFirst())
        guard (6...7).contains(args.count) else { throw ProofError.invalid }
        let app = NSApplication.shared
        let broker = Broker(executable: URL(fileURLWithPath: args[0]), extractor: args[1], library: args[2],
                            key: args[3], query: args[4])
        let catalog = try broker.catalog()
        let preview = Preview(broker: broker, assets: URL(fileURLWithPath: args[5]))
        let source = args[3] == "scan" ? "Invented Raster Leaf" : "Invented Field Atlas"
        if args.count == 7 {
            let mode = args[6]
            guard ["--atlas", "--live", "--scan", "--show"].contains(mode),
                  let attachment = catalog.entries.first else { throw ProofError.invalid }
            let headless = mode != "--show"
            let waitForFirst = mode == "--live" || !headless
            var switched = false
            app.setActivationPolicy(headless ? .prohibited : .accessory)
            let page: UInt32 = mode == "--scan" ? 1 : 3
            let show: (UInt32) -> Void = { page in
                preview.show(attachment: attachment.attachment, generation: catalog.generation,
                             page: page, source: source, passive: true)
            }
            preview.onEvidence = { [weak preview] actual, ink, count, text in
                guard ink else { exit(3) }
                if waitForFirst && !switched {
                    guard actual == 2, count > 0, text.contains("North Pier") else { exit(3) }
                    switched = true
                    DispatchQueue.main.async { show(page) }
                    return
                }
                guard actual == page,
                      (page == 1 ? count == 0 : count > 0 && text.contains("South Quay")) else { exit(3) }
                if headless {
                    DispatchQueue.main.async {
                        preview?.endProof()
                        DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) { exit(0) }
                    }
                }
            }
            preview.onFailure = { if headless { exit(4) } }
            if let first = attachment.matches.first?.pdf_page, first != page {
                show(first)
                if !waitForFirst { show(page) }
            } else {
                show(page)
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 20) { if headless { exit(2) } }
            withExtendedLifetime(preview) { app.run() }
            return
        }
        let window = NSWindow(contentRect: .zero, styleMask: [.titled, .closable, .resizable], backing: .buffered, defer: false)
        window.title = "Library"
        preview.owner = window
        window.contentView = NSHostingView(rootView: LibraryProof(catalog: catalog, source: source, preview: preview))
        window.setContentSize(NSSize(width: 460, height: 310))
        window.center()
        app.setActivationPolicy(.regular)
        window.makeKeyAndOrderFront(nil)
        app.activate(ignoringOtherApps: true)
        withExtendedLifetime((preview, window)) { app.run() }
    }
}
