import AppKit
import WebKit

@MainActor
private final class LocalPage: NSObject, WKURLSchemeHandler {
    static let origin = "ibis-reader://preview"
    static let url = URL(string: origin + "/index.html")!
    static let workerPolicy = "default-src 'none'; script-src ibis-reader://preview; connect-src 'none'; worker-src 'none'"
    static let policy = "default-src 'none'; script-src ibis-reader://preview; worker-src ibis-reader://preview; style-src ibis-reader://preview 'unsafe-inline'; connect-src ibis-reader://preview/page.json ibis-reader://preview/attachment ibis-reader://preview/cmaps/ ibis-reader://preview/fonts/; img-src blob: data:; font-src blob: data:; base-uri 'none'; form-action 'none'"

    let assets: URL
    let page: ReaderPageHeader
    private var data: Data?

    init(assets: URL, page: ReaderPageHeader, data: Data) {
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
            case "/decoders/jbig2_nowasm_fallback.js", "/decoders/openjpeg_nowasm_fallback.js":
                bytes = try Data(contentsOf: assets.appendingPathComponent("decoders").appendingPathComponent(url.lastPathComponent))
                mime = "text/javascript"
            case "/page.json":
                bytes = try JSONEncoder().encode(page)
                mime = "application/json"
            case "/attachment":
                guard let data else { throw URLError(.resourceUnavailable) }
                self.data = nil
                bytes = data
                mime = "application/octet-stream"
            default:
                let filename = url.lastPathComponent
                let folder = switch url.path {
                case "/cmaps/" + filename where filename.range(of: #"^[A-Za-z0-9_-]+\.bcmap$"#, options: .regularExpression) != nil: "cmaps"
                case "/fonts/" + filename where filename.range(of: #"^Foxit[A-Za-z]+\.pfb$"#, options: .regularExpression) != nil: "fonts"
                default: throw URLError(.resourceUnavailable)
                }
                bytes = try Data(contentsOf: assets.appendingPathComponent(folder).appendingPathComponent(filename))
                mime = "application/octet-stream"
            }
            let isWorkerScript = url.path == "/worker.mjs" || url.path.hasPrefix("/decoders/")
            let policy = isWorkerScript ? Self.workerPolicy : Self.policy
            let headers = ["Content-Type": mime, "Content-Security-Policy": policy,
                           "Access-Control-Allow-Origin": "*", "Cache-Control": "no-store"]
            guard let response = HTTPURLResponse(url: url, statusCode: 200, httpVersion: nil, headerFields: headers) else {
                throw URLError(.resourceUnavailable)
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
final class ReaderWindow: NSObject, NSWindowDelegate, WKNavigationDelegate, WKScriptMessageHandler {
    private static var crashedDocuments = Set<Data>()
    private let client: ReaderClient
    private let assets: URL
    private let window: NSWindow
    private let title = NSTextField(labelWithString: "")
    private let status = NSTextField(labelWithString: "")
    private let warning = NSTextField(wrappingLabelWithString: "")
    private let fit = NSPopUpButton(frame: .zero, pullsDown: false)
    private let container = NSView()
    private var web: WKWebView?
    private var reading: Task<Void, Never>?
    private var load: UInt64 = 0
    private var expectedPage: UInt32?
    private var displayedDigest: Data?
    private var paintDeadline: Task<Void, Never>?
    weak var owner: NSWindow?
    private var restoringFocus = true

    static var bundledAssets: URL? {
        guard Bundle.main.object(forInfoDictionaryKey: "IbisReaderQualification") as? Bool == true,
              let assets = Bundle.main.resourceURL?.appendingPathComponent("Reader", isDirectory: true),
              FileManager.default.fileExists(atPath: assets.appendingPathComponent("index.html").path) else { return nil }
        return assets
    }

    init(client: ReaderClient, assets: URL) {
        self.client = client
        self.assets = assets
        window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 640, height: 680),
                          styleMask: [.titled, .closable, .miniaturizable, .resizable], backing: .buffered, defer: false)
        super.init()
        window.title = String(localized: "PDF Preview")
        window.delegate = self
        NotificationCenter.default.addObserver(self, selector: #selector(applicationDidHide(_:)),
                                               name: NSApplication.didHideNotification, object: nil)
        window.isReleasedWhenClosed = false
        window.collectionBehavior.insert(.fullScreenPrimary)
        window.contentMinSize = NSSize(width: 380, height: 260)
        title.font = .systemFont(ofSize: 14, weight: .semibold)
        title.lineBreakMode = .byTruncatingTail
        status.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        status.textColor = .secondaryLabelColor
        status.lineBreakMode = .byTruncatingTail
        warning.stringValue = String(localized: "Some images exceeded the preview limit.")
        warning.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        warning.textColor = .secondaryLabelColor
        warning.isHidden = true
        let labels = NSStackView(views: [title, status, warning])
        labels.orientation = .vertical
        labels.alignment = .leading
        labels.spacing = 3
        labels.setContentHuggingPriority(.defaultLow, for: .horizontal)
        fit.addItems(withTitles: [String(localized: "Fit Page"), String(localized: "Fit Width")])
        fit.setAccessibilityLabel(String(localized: "Page size"))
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

    func show(_ match: LibraryMatch, source: String) {
        guard let anchor = match.readerAnchor, let page = match.passage.pdfPage else { return }
        invalidate()
        title.stringValue = source
        let current = load
        expectedPage = page
        status.stringValue = String(localized: "Opening PDF page \(page)…")
        placeBesideLibrary()
        window.makeKeyAndOrderFront(nil)
        paintDeadline = Task { [weak self] in
            try? await Task.sleep(for: .seconds(15))
            guard !Task.isCancelled, let self, self.load == current else { return }
            fail(String(localized: "This PDF page took too long to open."))
        }
        reading = Task { [weak self, client] in
            do {
                let (header, data, digest) = try await client.page(anchor, load: current, passage: match.passage)
                guard let self, self.load == current, !Task.isCancelled else { return }
                reading = nil
                guard !Self.crashedDocuments.contains(digest) else {
                    fail(String(localized: "Preview stopped on this PDF earlier."))
                    return
                }
                displayedDigest = digest
                render(header, data)
            } catch where !Task.isCancelled {
                guard let self, self.load == current else { return }
                let changed = (error as? ReaderFailure)?.code == "not-found" || error is LibraryEvidenceError
                fail(changed ? String(localized: "This PDF changed. Search Library again.")
                             : String(localized: "This PDF page could not be opened."))
            } catch {}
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
    }

    func invalidate() {
        load += 1
        expectedPage = nil
        displayedDigest = nil
        paintDeadline?.cancel()
        paintDeadline = nil
        fit.isEnabled = false
        warning.isHidden = true
        reading?.cancel()
        reading = nil
        if let web {
            web.configuration.userContentController.removeScriptMessageHandler(forName: "readerEvidence")
            web.navigationDelegate = nil
            web.removeFromSuperview()
            self.web = nil
            web.evaluateJavaScript("globalThis.stopPreview?.()") { [weak web] _, _ in web?.stopLoading() }
        }
        status.stringValue = String(localized: "Choose Preview Page in Library")
    }

    func windowWillClose(_ notification: Notification) {
        invalidate()
        if restoringFocus { owner?.makeKey() }
    }

    func windowDidMiniaturize(_ notification: Notification) { invalidate() }

    @objc private func applicationDidHide(_ notification: Notification) { invalidate() }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        guard webView === web else { return }
        if let displayedDigest { Self.crashedDocuments.insert(displayedDigest) }
        fail(String(localized: "The PDF preview stopped."))
    }

    func dismiss() {
        restoringFocus = false
        window.close()
        restoringFocus = true
    }

    @objc private func updateFit() {
        let width = fit.indexOfSelectedItem == 1
        web?.evaluateJavaScript("document.documentElement.classList.toggle('fit-width', \(width))")
    }

    private func render(_ header: ReaderPageHeader, _ data: Data) {
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        config.setURLSchemeHandler(LocalPage(assets: assets, page: header, data: data), forURLScheme: "ibis-reader")
        config.userContentController.add(self, name: "readerEvidence")
        let web = WKWebView(frame: container.bounds, configuration: config)
        web.autoresizingMask = [.width, .height]
        web.navigationDelegate = self
        container.addSubview(web)
        self.web = web
        if let printed = header.citePage {
            status.stringValue = String(localized: "PDF page \(header.page) of \(header.totalPages) · Printed page \(printed)")
        } else {
            status.stringValue = String(localized: "PDF page \(header.page) of \(header.totalPages)")
        }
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
            let unsupported = evidence["unsupported"] as? Bool == true
            fail(unsupported ? String(localized: "PDF preview needs a WebKit update.")
                             : String(localized: "This PDF page could not be rendered."))
        } else if evidence["load"] as? UInt64 == load,
                  let page = evidence["page"] as? UInt32, page == expectedPage {
            paintDeadline?.cancel()
            paintDeadline = nil
            fit.isEnabled = true
            warning.isHidden = evidence["omittedImages"] as? Bool != true
            updateFit()
        }
    }
}
