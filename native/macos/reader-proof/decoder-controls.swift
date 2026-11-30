import AppKit
import Foundation
import WebKit

@MainActor
private final class DecoderCheck: NSObject, WKURLSchemeHandler, WKScriptMessageHandler {
    private static let origin = URL(string: "ibis-reader://preview/index.html")!
    private let assets: URL
    private let pdf: Data
    private let policy: String
    private let workerPolicy: String
    private let shouldOmit: Bool
    private var web: WKWebView?

    init(assets: URL, pdf: Data, policy: String, workerPolicy: String, shouldOmit: Bool) {
        self.assets = assets
        self.pdf = pdf
        self.policy = policy
        self.workerPolicy = workerPolicy
        self.shouldOmit = shouldOmit
    }

    func start() {
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        config.setURLSchemeHandler(self, forURLScheme: "ibis-reader")
        config.userContentController.add(self, name: "decoderEvidence")
        let web = WKWebView(frame: CGRect(x: 0, y: 0, width: 640, height: 680), configuration: config)
        self.web = web
        web.load(URLRequest(url: Self.origin))
    }

    func webView(_ webView: WKWebView, start task: any WKURLSchemeTask) {
        guard let url = task.request.url else { task.didFailWithError(URLError(.badURL)); return }
        do {
            let body: Data
            let mime: String
            switch url.path {
            case "/index.html":
                body = Data("<!doctype html><script type='module' src='/check.mjs'></script>".utf8)
                mime = "text/html"
            case "/check.mjs":
                body = Data(Self.script.utf8)
                mime = "text/javascript"
            case "/worker.mjs", "/pdf.mjs":
                body = try Data(contentsOf: assets.appendingPathComponent(url.lastPathComponent))
                mime = "text/javascript"
            case "/page.json":
                body = Data(#"{"page":1,"load":1}"#.utf8)
                mime = "application/json"
            case "/attachment":
                body = pdf
                mime = "application/octet-stream"
            default:
                throw URLError(.resourceUnavailable)
            }
            let response = HTTPURLResponse(url: url, statusCode: 200, httpVersion: nil, headerFields: [
                "Content-Type": mime, "Access-Control-Allow-Origin": "*", "Cache-Control": "no-store",
                "Content-Security-Policy": url.path == "/worker.mjs" ? workerPolicy : policy,
            ])!
            task.didReceive(response)
            task.didReceive(body)
            task.didFinish()
        } catch {
            task.didFailWithError(error)
        }
    }

    func webView(_ webView: WKWebView, stop task: any WKURLSchemeTask) {}

    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        guard let evidence = message.body as? [String: Any],
              evidence["textPresent"] as? Bool == true,
              evidence["omitted"] as? Bool == shouldOmit,
              evidence["decoded"] as? Bool == !shouldOmit else {
            print("Unexpected decoder result:", message.body)
            exit(3)
        }
        print("Invented PDF kept its text. Image omitted:", shouldOmit)
        exit(0)
    }

    private static let script = """
    import { getDocument, OPS, PDFWorker } from "/pdf.mjs";

    try {
      const data = await (await fetch("/attachment")).arrayBuffer();
      const worker = new Worker("/worker.mjs", { type: "module" });
      let omitted = false;
      worker.addEventListener("message", ({ data }) => {
        if (data.readerOmittedImage) omitted = true;
      });
      const task = getDocument({ data, worker: new PDFWorker({ port: worker }), useWasm: false,
        useSystemFonts: true, useWorkerFetch: false, stopAtErrors: true, annotationMode: 0,
        isImageDecoderSupported: false, isOffscreenCanvasSupported: false,
        maxImageSize: 100_000_000, canvasMaxAreaInBytes: 16_000_000 });
      const page = await (await task.promise).getPage(1);
      const operations = await page.getOperatorList();
      const ids = operations.fnArray.flatMap((op, index) =>
        op === OPS.paintImageXObject ? [operations.argsArray[index][0]] : []);
      const images = await Promise.all(ids.map(id => new Promise(resolve => page.objs.get(id, resolve))));
      const text = await page.getTextContent();
      webkit.messageHandlers.decoderEvidence.postMessage({
        textPresent: text.items.some(item => item.str === "The glowing indicator marks the decoder test."),
        omitted, decoded: images.some(image => image?.data != null) ||
          operations.fnArray.some(op => op === OPS.paintInlineImageXObject ||
            op === OPS.paintImageMaskXObject || op === OPS.paintSolidColorImageMask)
      });
      worker.terminate();
    } catch (error) {
      webkit.messageHandlers.decoderEvidence.postMessage({ error: String(error) });
    }
    """

}

@main
private struct Main {
    @MainActor static func main() throws {
        let args = CommandLine.arguments
        guard args.count == 6 else { exit(2) }
        let check = DecoderCheck(assets: URL(fileURLWithPath: args[1]),
                                 pdf: try Data(contentsOf: URL(fileURLWithPath: args[2])),
                                 policy: args[3], workerPolicy: args[4], shouldOmit: args[5] == "omit")
        let app = NSApplication.shared
        app.setActivationPolicy(.prohibited)
        check.start()
        DispatchQueue.main.asyncAfter(deadline: .now() + 15) { exit(5) }
        withExtendedLifetime(check) { app.run() }
    }
}
