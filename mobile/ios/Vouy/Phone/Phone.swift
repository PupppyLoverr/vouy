import SafariServices
import UIKit

@MainActor final class Phone: NSObject {
    let window: UIWindow
    let cache: URL
    var send: (Event) -> Void = { _ in }
    var hiding = false
    var cover: UIView?
    let voice = Voice()
    let ears = Ears()
    let notes = Notes()
    let picker = Picker()
    let live = Live()
    var signing: AnyObject?

    init(window: UIWindow, cache: URL) {
        self.window = window
        self.cache = cache
        super.init()
        voice.phone = self
        ears.phone = self
        notes.phone = self
        picker.phone = self
    }

    func owns(_ cmd: Cmd) -> Bool {
        switch cmd {
        case .open, .close, .root, .bars, .draw, .scrollTo, .focus, .blur, .pulled, .toast, .web: false
        default: true
        }
    }

    func run(_ cmd: Cmd) -> Bool {
        guard owns(cmd) else { return false }
        switch cmd {
        case .haptic(let tap): haptic(tap)
        case .copy(let text): UIPasteboard.general.string = text
        case .share(let text, let url, let path): share(text: text, url: url, path: path)
        case .visit(let url): visit(url)
        case .signIn(let url, let scheme): signIn(url, scheme: scheme)
        case .pick(let source, let many): picker.pick(source, many: many)
        case .ask(let need): ask(need)
        case .unlock(let reason): unlock(reason)
        case .hide(let on): hiding = on
        case .speak(let text, let name, let rate): voice.speak(text, voice: name, rate: rate)
        case .hush: voice.hush()
        case .listen(let on): on ? ears.start() : ears.stop()
        case .call(let on, let speaker): voice.call(on, speaker: speaker)
        case .badge(let n): notes.badge(Int(n))
        case .notify(let id, let title, let body, let thread, let actions): notes.notify(id: id, title: title, body: body, thread: thread, actions: actions)
        case .unnotify(let id): notes.forget(id)
        case .live(let json): live.show(json)
        case .widgets(let json): Shelf.save(json)
        case .icon(let name): Task { try? await UIApplication.shared.setAlternateIconName(name) }
        case .theme(let dark): window.overrideUserInterfaceStyle = dark.map { $0 ? .dark : .light } ?? .unspecified
        case .awake(let on): UIApplication.shared.isIdleTimerDisabled = on
        default: break
        }
        return true
    }

    func watch() {
        let center = NotificationCenter.default
        center.addObserver(self, selector: #selector(front), name: UIApplication.didBecomeActiveNotification, object: nil)
        center.addObserver(self, selector: #selector(leaving), name: UIApplication.willResignActiveNotification, object: nil)
        center.addObserver(self, selector: #selector(back), name: UIApplication.didEnterBackgroundNotification, object: nil)
        center.addObserver(self, selector: #selector(still), name: UIAccessibility.reduceMotionStatusDidChangeNotification, object: nil)
        center.addObserver(self, selector: #selector(zone), name: .NSSystemTimeZoneDidChange, object: nil)
        window.registerForTraitChanges([UITraitUserInterfaceStyle.self]) { [weak self] (view: UIWindow, old: UITraitCollection) in
            guard let self, view.traitCollection.userInterfaceStyle != old.userInterfaceStyle else { return }
            self.send(.dark(on: view.traitCollection.userInterfaceStyle != .light))
        }
        notes.start()
    }

    var top: UIViewController? {
        var at = window.rootViewController
        while let next = at?.presentedViewController, !next.isBeingDismissed { at = next }
        return at
    }

    @objc private func front() {
        cover?.removeFromSuperview()
        cover = nil
        send(.front)
    }

    @objc private func leaving() {
        guard hiding, cover == nil else { return }
        let blur = UIVisualEffectView(effect: UIBlurEffect(style: .systemUltraThinMaterialDark))
        blur.frame = window.bounds
        blur.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        window.addSubview(blur)
        cover = blur
    }

    @objc private func back() {
        send(.back)
    }

    @objc private func still() {
        send(.still(on: UIAccessibility.isReduceMotionEnabled))
    }

    @objc private func zone() {
        send(.zone(seconds: Int32(TimeZone.current.secondsFromGMT())))
    }

    func haptic(_ tap: Tap) {
        switch tap {
        case .light: UIImpactFeedbackGenerator(style: .light).impactOccurred()
        case .medium: UIImpactFeedbackGenerator(style: .medium).impactOccurred()
        case .heavy: UIImpactFeedbackGenerator(style: .heavy).impactOccurred()
        case .select: UISelectionFeedbackGenerator().selectionChanged()
        case .good: UINotificationFeedbackGenerator().notificationOccurred(.success)
        case .warn: UINotificationFeedbackGenerator().notificationOccurred(.warning)
        case .bad: UINotificationFeedbackGenerator().notificationOccurred(.error)
        }
    }

    func share(text: String?, url: String?, path: String?) {
        var items: [Any] = []
        if let text, !text.isEmpty { items.append(text) }
        if let url, let link = URL(string: url) { items.append(link) }
        if let path { items.append(URL(fileURLWithPath: path)) }
        guard !items.isEmpty, let top else { return }
        let sheet = UIActivityViewController(activityItems: items, applicationActivities: nil)
        if let pop = sheet.popoverPresentationController {
            pop.sourceView = window
            pop.sourceRect = CGRect(x: window.bounds.midX, y: window.bounds.maxY - 80, width: 1, height: 1)
        }
        top.present(sheet, animated: true)
    }

    func visit(_ link: String) {
        guard let url = URL(string: link) else { return }
        if url.scheme == "http" || url.scheme == "https", let top {
            let safari = SFSafariViewController(url: url)
            safari.dismissButtonStyle = .close
            top.present(safari, animated: true)
        } else {
            UIApplication.shared.open(url)
        }
    }
}
