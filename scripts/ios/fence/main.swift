import AppKit
import WebKit

@MainActor func page(_ name: String, _ port: String) -> String {
    "<title>\(name)</title><img src=\"http://localhost:\(port)/\(name)-img\"><script>fetch('http://localhost:\(port)/\(name)-fetch').catch(function () {})</script><iframe src=\"http://localhost:\(port)/\(name)-frame\"></iframe><img src=\"http://a@localhost:\(port)/\(name)-named\">"
}

@MainActor func look(fenced: Bool, _ load: (WKWebView) -> Void) async throws {
    let config = WKWebViewConfiguration()
    config.websiteDataStore = .nonPersistent()
    if fenced, let list = try await Fence.list() { config.userContentController.add(list) }
    let web = WKWebView(frame: NSRect(x: 0, y: 0, width: 390, height: 844), configuration: config)
    load(web)
    try await Task.sleep(nanoseconds: 4_000_000_000)
    print("looked at", web.title ?? "nothing")
}

let app = NSApplication.shared
app.setActivationPolicy(.prohibited)
let (home, other) = (CommandLine.arguments[1], CommandLine.arguments[2])
Task { @MainActor in
    do {
        let far = URL(string: "http://outside.example/")
        try await look(fenced: false) { $0.loadHTMLString(page("open", other), baseURL: far) }
        try await look(fenced: true) { $0.loadHTMLString(page("outside", other), baseURL: far) }
        try await look(fenced: true) { $0.load(URLRequest(url: URL(string: "http://localhost:\(home)/home")!)) }
        exit(0)
    } catch {
        print("failed:", error)
        exit(1)
    }
}
app.run()
