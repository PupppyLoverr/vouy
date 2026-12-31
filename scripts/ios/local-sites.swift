import AppKit
import CryptoKit
import Network
import WebKit

@MainActor final class Look: NSObject, WKNavigationDelegate {
    let web: WKWebView
    var done: CheckedContinuation<String, Never>?

    init(port: UInt16, pin: String) {
        let tls = NWProtocolTLS.Options()
        sec_protocol_options_set_verify_block(tls.securityProtocolOptions, { @Sendable _, trust, done in
            let chain = SecTrustCopyCertificateChain(sec_trust_copy_ref(trust).takeRetainedValue()) as? [SecCertificate]
            let hash = chain?.first.map { Data(SHA256.hash(data: SecCertificateCopyData($0) as Data)).base64EncodedString() } ?? ""
            done(hash.replacingOccurrences(of: "+", with: "-").replacingOccurrences(of: "/", with: "_").replacingOccurrences(of: "=", with: "") == pin)
        }, DispatchQueue.global())
        var proxy = ProxyConfiguration(httpCONNECTProxy: .hostPort(host: "127.0.0.1", port: NWEndpoint.Port(rawValue: port)!), tlsOptions: tls)
        proxy.matchDomains = ["localhost", "127.0.0.1", "::1"]
        proxy.applyCredential(username: "vouy", password: "pass")
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        config.websiteDataStore.proxyConfigurations = [proxy]
        web = WKWebView(frame: NSRect(x: 0, y: 0, width: 390, height: 844), configuration: config)
        super.init()
        web.navigationDelegate = self
    }

    func open(_ url: String) async -> String {
        await withCheckedContinuation { c in
            done = c
            web.load(URLRequest(url: URL(string: url)!, timeoutInterval: 20))
        }
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        done?.resume(returning: webView.title ?? "")
        done = nil
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        done?.resume(returning: "failed: \(error.localizedDescription)")
        done = nil
    }
}

let app = NSApplication.shared
app.setActivationPolicy(.prohibited)
let port = UInt16(CommandLine.arguments[1])!
let pin = CommandLine.arguments[2]
Task { @MainActor in
    let look = Look(port: port, pin: pin)
    print("127.0.0.1:", await look.open("http://127.0.0.1:39998/"))
    print("localhost:", await look.open("http://localhost:39999/"))
    let ask = "return await fetch('https://raw.githubusercontent.com/github/gitignore/main/README.md').then(function (r) { return String(r.ok) }, function (e) { return String(e) })"
    let outside = try? await look.web.callAsyncJavaScript(ask, contentWorld: .page)
    print("outside:", outside.map { "\($0 ?? "nothing")" } ?? "nothing")
    exit(0)
}
app.run()
