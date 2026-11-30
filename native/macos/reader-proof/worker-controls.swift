import AppKit
import Foundation
import WebKit

@MainActor
final class Qualification: NSObject, WKURLSchemeHandler, WKScriptMessageHandler {
    private let origin = "ibis-reader://preview"
    private let enforced: String
    private let probe: String
    private var web: WKWebView?
    init(enforced: String, probe: String) {
        self.enforced = enforced
        self.probe = probe
        super.init()
    }

    func start() {
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        config.setURLSchemeHandler(self, forURLScheme: "ibis-reader")
        config.userContentController.add(self, name: "evidence")
        web = WKWebView(frame: .zero, configuration: config)
        web?.load(URLRequest(url: URL(string: origin + "/index.html")!))
    }

    func webView(_ webView: WKWebView, start task: any WKURLSchemeTask) {
        guard let url = task.request.url else { task.didFailWithError(URLError(.badURL)); return }
        let body: String
        let mime: String
        let policy: String
        switch url.path {
        case "/index.html":
            mime = "text/html"
            policy = "default-src 'none'; script-src ibis-reader://preview; worker-src ibis-reader://preview"
            body = "<!doctype html><script type='module' src='/driver.mjs'></script>"
        case "/driver.mjs":
            mime = "text/javascript"
            policy = "default-src 'none'"
            body = """
            const controls = await Promise.all(["/positive.mjs", "/enforced.mjs"].map(path => new Promise((resolve, reject) => {
              const worker = new Worker(path, {type: "module"});
              worker.onmessage = ({data}) => { worker.terminate(); resolve(data); };
              worker.onerror = reject;
            })));
            webkit.messageHandlers.evidence.postMessage(controls);
            """
        case "/positive.mjs", "/enforced.mjs":
            mime = "text/javascript"
            policy = url.path == "/enforced.mjs" ? enforced :
                "default-src 'none'; script-src ibis-reader://preview 'wasm-unsafe-eval'; connect-src ibis-reader://preview/page.json"
            body = probe
        case "/page.json":
            mime = "application/json"
            policy = "default-src 'none'"
            body = #"{"value":"invented"}"#
        default:
            task.didFailWithError(URLError(.resourceUnavailable))
            return
        }
        let response = HTTPURLResponse(url: url, statusCode: 200, httpVersion: nil, headerFields: [
            "Content-Type": mime, "Content-Security-Policy": policy, "Access-Control-Allow-Origin": "*",
        ])!
        task.didReceive(response)
        task.didReceive(Data(body.utf8))
        task.didFinish()
    }

    func webView(_ webView: WKWebView, stop task: any WKURLSchemeTask) {}

    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        guard let results = message.body as? [[String: Bool]], results.count == 2 else { exit(4) }
        let positive = results[0]
        let enforced = results[1]
        print("Open-policy worker fetch/compile succeeded:", positive["fetchRefused"] == false, positive["wasmRefused"] == false)
        print("Reader-policy worker fetch/compile refused:", enforced["fetchRefused"] == true, enforced["wasmRefused"] == true)
        exit(positive["fetchRefused"] == false && positive["wasmRefused"] == false &&
             enforced["fetchRefused"] == true && enforced["wasmRefused"] == true ? 0 : 3)
    }
}

@main
struct Main {
    @MainActor static func main() throws {
        let path = URL(fileURLWithPath: CommandLine.arguments[1])
        let probe = try String(contentsOf: path, encoding: .utf8)
        let q = Qualification(enforced: CommandLine.arguments[2], probe: probe)
        let app = NSApplication.shared
        app.setActivationPolicy(.prohibited)
        q.start()
        DispatchQueue.main.asyncAfter(deadline: .now() + 15) { exit(2) }
        withExtendedLifetime(q) { app.run() }
    }
}
