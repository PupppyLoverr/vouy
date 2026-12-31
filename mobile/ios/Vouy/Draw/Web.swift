import CryptoKit
import Network
import UIKit
import WebKit

@MainActor final class Relay: NSObject, WKScriptMessageHandler {
    weak var to: WebItem?

    init(_ to: WebItem) {
        self.to = to
    }

    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        to?.heard(message.body)
    }
}

final class WebItem: ItemView, WKNavigationDelegate, WKUIDelegate {
    var web: WKWebView?
    var net = ""
    var fell = Date.distantPast
    var pin: String?
    var place: String?
    var loaded = ""
    var ready = false
    var waiting = false
    var night = false
    var tint: NSKeyValueObservation?
    var watch: [NSKeyValueObservation] = []

    override var sort: Sort { .web }
    override var catches: Bool { true }

    static let console = #"""
    (function(){if(window.__vouyLog)return;window.__vouyLog=1;var post=function(l,a){try{window.webkit.messageHandlers.vouy.postMessage({kind:'console',level:l,text:Array.prototype.map.call(a,function(x){try{return typeof x==='string'?x:JSON.stringify(x)}catch(e){return String(x)}}).join(' ')})}catch(e){}};['log','info','warn','error','debug'].forEach(function(l){var o=console[l];console[l]=function(){post(l,arguments);if(o)o.apply(console,arguments)}});window.addEventListener('error',function(e){post('error',[e.message])});})();
    """#

    static let pick = #"""
    (function(){if(window.__vouyPick){if(window.__vouyUnpick)window.__vouyUnpick();return}window.__vouyPick=1;var box=document.createElement('div');box.style.cssText='position:fixed;pointer-events:none;border:2px solid #7aa2ff;border-radius:4px;z-index:2147483647;left:0;top:0;width:0;height:0';document.documentElement.appendChild(box);function path(el){var p=[];while(el&&el.nodeType===1&&p.length<8){var s=el.tagName.toLowerCase();if(el.id){p.unshift(s+'#'+el.id);break}var i=1,sib=el;while((sib=sib.previousElementSibling))if(sib.tagName===el.tagName)i++;p.unshift(s+':nth-of-type('+i+')');el=el.parentElement}return p.join(' > ')}function off(){document.removeEventListener('click',pick,true);window.__vouyPick=0;window.__vouyUnpick=null}function pick(e){e.preventDefault();e.stopPropagation();var el=e.target,r=el.getBoundingClientRect();box.style.left=r.left+'px';box.style.top=r.top+'px';box.style.width=r.width+'px';box.style.height=r.height+'px';window.webkit.messageHandlers.vouy.postMessage({kind:'part',path:path(el),text:(el.innerText||el.alt||el.value||'').slice(0,800)});off();setTimeout(function(){box.remove()},700)}window.__vouyUnpick=function(){off();box.remove()};document.addEventListener('click',pick,true)})();
    """#

    func make(proxy: String?, pass: String?, pin: String?) -> WKWebView {
        let config = WKWebViewConfiguration()
        let content = WKUserContentController()
        content.add(Relay(self), name: "vouy")
        content.addUserScript(WKUserScript(source: WebItem.console, injectionTime: .atDocumentStart, forMainFrameOnly: false))
        config.userContentController = content
        config.allowsInlineMediaPlayback = true
        if let proxy, !Phone.preview, let endpoint = WebItem.endpoint(proxy) {
            let store = WKWebsiteDataStore.nonPersistent()
            var p = ProxyConfiguration(httpCONNECTProxy: endpoint, tlsOptions: WebItem.tls(pin: pin))
            p.matchDomains = ["localhost", "127.0.0.1", "::1"]
            if let pass, !pass.isEmpty { p.applyCredential(username: "vouy", password: pass) }
            store.proxyConfigurations = [p]
            config.websiteDataStore = store
        }
        let w = WKWebView(frame: bounds, configuration: config)
        w.navigationDelegate = self
        w.uiDelegate = self
        w.isOpaque = false
        w.backgroundColor = .clear
        w.scrollView.contentInsetAdjustmentBehavior = .never
        w.allowsBackForwardNavigationGestures = true
        w.scrollView.scrollsToTop = false
        return w
    }

    static func endpoint(_ proxy: String) -> NWEndpoint? {
        guard let at = split(proxy), let port = NWEndpoint.Port(rawValue: at.1) else { return nil }
        return .hostPort(host: NWEndpoint.Host(at.0), port: port)
    }

    nonisolated static func split(_ proxy: String) -> (String, UInt16)? {
        let text = proxy.replacingOccurrences(of: "http://", with: "").replacingOccurrences(of: "https://", with: "")
        guard let cut = text.lastIndex(of: ":"), let port = UInt16(text[text.index(after: cut)...]) else { return nil }
        let host = String(text[..<cut]).trimmingCharacters(in: CharacterSet(charactersIn: "[]"))
        return host.isEmpty ? nil : (host, port)
    }

    nonisolated static func tls(pin: String?) -> NWProtocolTLS.Options {
        let tls = NWProtocolTLS.Options()
        guard let pin else { return tls }
        sec_protocol_options_set_verify_block(tls.securityProtocolOptions, { @Sendable _, trust, done in
            done(WebItem.matches(sec_trust_copy_ref(trust).takeRetainedValue(), pin))
        }, DispatchQueue.global(qos: .userInitiated))
        return tls
    }

    nonisolated static func matches(_ trust: SecTrust, _ pin: String) -> Bool {
        guard let chain = SecTrustCopyCertificateChain(trust) as? [SecCertificate], let leaf = chain.first else { return false }
        let hash = Data(SHA256.hash(data: SecCertificateCopyData(leaf) as Data)).base64EncodedString()
        return hash.replacingOccurrences(of: "+", with: "-").replacingOccurrences(of: "/", with: "_").replacingOccurrences(of: "=", with: "") == pin
    }

    func webView(_ webView: WKWebView, respondTo challenge: URLAuthenticationChallenge) async -> (URLSession.AuthChallengeDisposition, URLCredential?) {
        let space = challenge.protectionSpace
        guard space.authenticationMethod == NSURLAuthenticationMethodServerTrust, let trust = space.serverTrust else { return (.performDefaultHandling, nil) }
        let host = space.host.trimmingCharacters(in: CharacterSet(charactersIn: "[]")).lowercased()
        guard let pin, let place, let at = WebItem.split(place), at.0.lowercased() == host, Int(at.1) == space.port else {
            return (.performDefaultHandling, nil)
        }
        guard WebItem.matches(trust, pin) else { return (.cancelAuthenticationChallenge, nil) }
        return (.useCredential, URLCredential(trust: trust))
    }

    override func show(_ kind: Kind, was: Kind?) {
        guard case .web(let url, let html, let proxy, let pass, let padTop, let padBottom, let rev, let dark, let sure) = kind else { return }
        if !ready {
            guard !waiting else { return }
            waiting = true
            Start.afterFirstFrame {
                Task { @MainActor [weak self] in
                    try? await Task.sleep(nanoseconds: 60_000_000)
                    guard let self else { return }
                    self.waiting = false
                    self.ready = true
                    if let k = self.item?.kind { self.show(k, was: nil) }
                }
            }
            return
        }
        let key = "\(proxy ?? "")|\(pass ?? "")|\(sure ?? "")"
        if web == nil || key != net {
            web?.removeFromSuperview()
            pin = sure
            place = proxy
            let w = make(proxy: proxy, pass: pass, pin: sure)
            web = w
            night = false
            tint = w.observe(\.underPageBackgroundColor) { [weak self] _, _ in
                Task { @MainActor [weak self] in
                    guard let self, let now = self.web, self.shade(now) != self.night else { return }
                    self.night = self.shade(now)
                    self.page(now.isLoading)
                }
            }
            watch = [
                w.observe(\.url) { [weak self] v, _ in self?.moved(v) },
                w.observe(\.title) { [weak self] v, _ in self?.moved(v) },
                w.observe(\.canGoBack) { [weak self] v, _ in self?.moved(v) },
                w.observe(\.canGoForward) { [weak self] v, _ in self?.moved(v) },
            ]
            net = key
            loaded = ""
            slot(3, w)
        }
        guard let w = web else { return }
        let insets = UIEdgeInsets(top: cg(padTop), left: 0, bottom: cg(padBottom), right: 0)
        if w.scrollView.contentInset != insets {
            w.scrollView.contentInset = insets
            w.scrollView.verticalScrollIndicatorInsets = insets
        }
        w.overrideUserInterfaceStyle = dark ? .dark : .light
        if padTop == 0 { w.underPageBackgroundColor = dark ? .black : .white }
        let want = "\(url)#\(rev)#\(html?.hashValue ?? 0)"
        guard want != loaded else { return }
        loaded = want
        if let html {
            w.loadHTMLString(html, baseURL: URL(string: url))
        } else if let u = URL(string: url) {
            if u.isFileURL {
                w.loadFileURL(u, allowingReadAccessTo: u.deletingLastPathComponent())
                return
            }
            var again = false
            if case .web(_, _, _, _, _, _, let r, _, _) = was { again = r != rev }
            if w.url == nil || w.url?.absoluteString != u.absoluteString || again { w.load(URLRequest(url: u)) }
        }
    }

    nonisolated func moved(_ w: WKWebView) {
        Task { @MainActor in
            guard self.web === w else { return }
            self.page(w.isLoading)
        }
    }

    func step(_ s: WebStep) {
        guard let w = web else { return }
        switch s {
        case .back: w.goBack()
        case .forward: w.goForward()
        case .reload: w.reload()
        case .stop: w.stopLoading()
        case .pick: w.evaluateJavaScript(WebItem.pick)
        case .snapshot:
            Task { [weak self] in
                guard let self, let image = try? await w.takeSnapshot(configuration: nil), let data = image.pngData() else { return }
                let url = FileManager.default.temporaryDirectory.appendingPathComponent("snap-\(UUID().uuidString).png")
                do {
                    try data.write(to: url)
                    if let n = self.item { self.surface?.did(n.id, .snapshot(path: url.path)) }
                } catch {}
            }
        }
    }

    func heard(_ body: Any) {
        guard let n = item, let d = body as? [String: Any] else { return }
        switch d["kind"] as? String {
        case "console":
            surface?.did(n.id, .console(level: d["level"] as? String ?? "log", text: d["text"] as? String ?? ""))
        case "part":
            surface?.did(n.id, .part(path: d["path"] as? String ?? "", text: d["text"] as? String ?? ""))
        default:
            break
        }
    }

    func reach(_ w: WKWebView) {
        guard w.scrollView.contentInset.top > 0, w.url?.isFileURL != true else { return }
        w.isOpaque = true
        w.underPageBackgroundColor = nil
    }

    func shade(_ w: WKWebView) -> Bool {
        guard w.isOpaque, let color = w.underPageBackgroundColor else { return false }
        var r: CGFloat = 1
        var g: CGFloat = 1
        var b: CGFloat = 1
        var a: CGFloat = 1
        guard color.resolvedColor(with: w.traitCollection).getRed(&r, green: &g, blue: &b, alpha: &a), a > 0.5 else { return false }
        return r * 0.3 + g * 0.6 + b * 0.1 < 0.45
    }

    func page(_ loading: Bool) {
        guard let n = item, let w = web else { return }
        if !loading { night = shade(w) }
        surface?.did(n.id, .page(url: w.url?.absoluteString ?? "", title: w.title ?? "", loading: loading, back: w.canGoBack, forward: w.canGoForward, night: night))
    }

    func webView(_ webView: WKWebView, didStartProvisionalNavigation navigation: WKNavigation!) {
        page(true)
    }

    func webView(_ webView: WKWebView, didCommit navigation: WKNavigation!) {
        reach(webView)
        page(true)
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        page(false)
    }

    func broke(_ error: Error) {
        let e = error as NSError
        guard e.code != NSURLErrorCancelled, !(e.domain == "WebKitErrorDomain" && e.code == 102) else { return page(false) }
        guard let n = item else { return }
        let url = e.userInfo[NSURLErrorFailingURLStringErrorKey] as? String ?? web?.url?.absoluteString ?? ""
        surface?.did(n.id, .broke(url: url, code: Int32(clamping: e.code)))
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        let now = Date()
        guard now.timeIntervalSince(fell) > 10 else {
            if let n = item { surface?.did(n.id, .broke(url: webView.url?.absoluteString ?? "", code: 0)) }
            return
        }
        fell = now
        guard let k = item?.kind, case .web(_, let html, _, _, _, _, _, _, _) = k, html != nil else { return _ = webView.reload() }
        loaded = ""
        show(k, was: nil)
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        broke(error)
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        broke(error)
    }

    func webView(_ webView: WKWebView, decidePolicyFor navigationAction: WKNavigationAction) async -> WKNavigationActionPolicy {
        guard let url = navigationAction.request.url else { return .allow }
        let scheme = url.scheme?.lowercased() ?? ""
        let web = own(url) || ["http", "https", "about", "data", "blob"].contains(scheme)
        if !web || navigationAction.targetFrame == nil {
            if let n = item { surface?.did(n.id, .link(url: url.absoluteString)) }
            return .cancel
        }
        return .allow
    }

    func own(_ url: URL) -> Bool {
        guard url.isFileURL, case .web(let shown, _, _, _, _, _, _, _, _)? = item?.kind, let mine = URL(string: shown) else { return false }
        return mine.standardizedFileURL.path == url.standardizedFileURL.path
    }

    func webView(_ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration, for navigationAction: WKNavigationAction, windowFeatures: WKWindowFeatures) -> WKWebView? {
        if let url = navigationAction.request.url, let n = item { surface?.did(n.id, .link(url: url.absoluteString)) }
        return nil
    }

    override func speak(_ n: Item) {
        super.speak(n)
        wordless = false
        isAccessibilityElement = false
    }

    override func recycle() {
        super.recycle()
        web?.stopLoading()
        web?.configuration.userContentController.removeAllScriptMessageHandlers()
        web?.removeFromSuperview()
        web = nil
        watch = []
        slots[3] = nil
        loaded = ""
        net = ""
        pin = nil
        place = nil
    }
}
