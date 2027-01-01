import CoreText
import UIKit
import os

final class Deck: UIViewController, UIGestureRecognizerDelegate {
    weak var stage: Stage?
    var link: CADisplayLink?

    override func loadView() {
        let v = UIView()
        v.backgroundColor = .black
        view = v
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        let c = NotificationCenter.default
        c.addObserver(self, selector: #selector(keyboardMoved(_:)), name: UIResponder.keyboardWillChangeFrameNotification, object: nil)
        c.addObserver(self, selector: #selector(keyboardMoved(_:)), name: UIResponder.keyboardWillHideNotification, object: nil)
        c.addObserver(self, selector: #selector(motionChanged), name: UIAccessibility.reduceMotionStatusDidChangeNotification, object: nil)
        registerForTraitChanges([UITraitUserInterfaceStyle.self], action: #selector(styled))
        registerForTraitChanges([UITraitPreferredContentSizeCategory.self, UITraitLegibilityWeight.self], action: #selector(resized))
        let rest = UITapGestureRecognizer(target: self, action: #selector(restKeys))
        rest.cancelsTouchesInView = false
        rest.delegate = self
        view.addGestureRecognizer(rest)
    }

    @objc func restKeys() {
        stage?.window.endEditing(true)
    }

    func gestureRecognizer(_ g: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
        stage?.idle(touch) ?? false
    }

    func gestureRecognizer(_ g: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool {
        true
    }

    override var preferredStatusBarStyle: UIStatusBarStyle {
        (stage?.topDark ?? true) ? .lightContent : .darkContent
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        stage?.laid()
    }

    override func viewSafeAreaInsetsDidChange() {
        super.viewSafeAreaInsetsDidChange()
        stage?.laid()
    }

    override func viewWillTransition(to size: CGSize, with coordinator: UIViewControllerTransitionCoordinator) {
        super.viewWillTransition(to: size, with: coordinator)
        coordinator.animate(alongsideTransition: { [weak self] _ in
            self?.view.layoutIfNeeded()
            self?.stage?.laid()
        })
    }

    @objc func keyboardMoved(_ n: Notification) {
        guard let info = n.userInfo else { return }
        let duration = (info[UIResponder.keyboardAnimationDurationUserInfoKey] as? NSNumber)?.doubleValue ?? 0.25
        let curve = (info[UIResponder.keyboardAnimationCurveUserInfoKey] as? NSNumber)?.uintValue ?? 7
        var h: CGFloat = 0
        if n.name != UIResponder.keyboardWillHideNotification, let end = (info[UIResponder.keyboardFrameEndUserInfoKey] as? NSValue)?.cgRectValue, let screen = view.window?.screen {
            let local = view.convert(end, from: screen.coordinateSpace)
            if local.width >= view.bounds.width - 1 { h = max(0, view.bounds.maxY - local.minY) }
        }
        stage?.elsewhere = h > 0 && (info[UIResponder.keyboardIsLocalUserInfoKey] as? NSNumber)?.boolValue == false
        stage?.keyboardMoved(h, duration, UIView.AnimationOptions(rawValue: curve << 16))
    }

    @objc func motionChanged() {
        stage?.motionChanged()
    }

    @objc func styled() {
        stage?.styled()
    }

    @objc func resized() {
        stage?.laid()
    }

    func wantFrame() {
        if link == nil {
            let l = CADisplayLink(target: self, selector: #selector(tick))
            l.add(to: .main, forMode: .common)
            link = l
        }
        link?.isPaused = false
    }

    @objc func tick() {
        guard let stage, stage.tick() else {
            link?.isPaused = true
            return
        }
    }
}

@MainActor final class Stage {
    static var sudden = false
    let window: UIWindow
    let send: (Event) -> [Cmd]
    let deck = Deck()
    var surfaces: [UInt32: Surface] = [:]
    var roots: [UInt32] = []
    var root: UInt32?
    var stack: [UInt32] = []
    var pool: [Sort: [ItemView]] = [:]
    var still = UIAccessibility.isReduceMotionEnabled
    var lastRoom: Room?
    var keyboard: (TimeInterval, UIView.AnimationOptions) = (0.25, .curveEaseInOut)
    var keyboardH: CGFloat = 0
    var elsewhere = false
    var keys: (CGFloat, TimeInterval, UIView.AnimationOptions)?
    var busy = false
    var waiting: [Event] = []
    var soonKeys: [String] = []
    var soonEvents: [String: Event] = [:]
    var woken = false
    var swiping: [Surface] = []
    var leaving: [Surface] = []
    let shade = UIView()

    init(window: UIWindow, send: @escaping (Event) -> [Cmd]) {
        self.window = window
        self.send = send
        deck.stage = self
        window.backgroundColor = .black
        window.rootViewController = deck
        deck.loadViewIfNeeded()
        deck.view.frame = window.bounds
        shade.backgroundColor = .black
        shade.isUserInteractionEnabled = false
        shade.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    }

    static func fonts(_ files: [Data]) {
        for data in files {
            guard let provider = CGDataProvider(data: data as CFData), let font = CGFont(provider), let name = font.postScriptName as String? else { continue }
            if UIFont(name: name, size: 12) != nil { continue }
            CTFontManagerRegisterGraphicsFont(font, nil)
            if UIFont(name: name, size: 12) == nil {
                Logger(subsystem: "uy.vo.mobile", category: "start").error("font missing \(name, privacy: .public)")
            }
        }
        Fonts.kept.removeAll()
    }

    func measure() -> Room {
        let b = deck.view.bounds.size == .zero ? window.bounds.size : deck.view.bounds.size
        let s = window.safeAreaInsets
        return Room(w: Float(b.width), h: Float(b.height), top: Float(s.top), right: Float(s.right), bottom: Float(s.bottom), left: Float(s.left), text: Float(UIFontMetrics(forTextStyle: .body).scaledValue(for: 17, compatibleWith: window.traitCollection) / 17), bold: window.traitCollection.legibilityWeight == .bold)
    }

    func room() -> Room {
        window.layoutIfNeeded()
        let r = measure()
        lastRoom = r
        return r
    }

    func laid() {
        guard let last = lastRoom else { return }
        let r = measure()
        if r != last {
            lastRoom = r
            tell(.room(room: r))
        }
    }

    func tell(_ e: Event) {
        if busy {
            waiting.append(e)
            return
        }
        busy = true
        let cmds = send(e)
        for c in cmds { handle(c) }
        busy = false
        drain()
    }

    func run(_ cmds: [Cmd]) {
        if busy {
            for c in cmds { handle(c) }
            return
        }
        busy = true
        for c in cmds { handle(c) }
        busy = false
        drain()
    }

    func drain() {
        while !busy, !waiting.isEmpty {
            tell(waiting.removeFirst())
        }
    }

    func wake() {
        woken = true
        deck.wantFrame()
    }

    func soon(_ key: String, _ e: Event) {
        if soonEvents[key] == nil { soonKeys.append(key) }
        soonEvents[key] = e
        deck.wantFrame()
    }

    func flushSoon(_ key: String) {
        guard let e = soonEvents.removeValue(forKey: key) else { return }
        soonKeys.removeAll { $0 == key }
        tell(e)
    }

    func tick() -> Bool {
        let keys = soonKeys
        soonKeys.removeAll()
        let found = keys.compactMap { soonEvents.removeValue(forKey: $0) }
        for e in found { tell(e) }
        if woken {
            woken = false
            tell(.woke)
            return true
        }
        return !found.isEmpty
    }

    func keyboardMoved(_ h: CGFloat, _ duration: TimeInterval, _ curve: UIView.AnimationOptions) {
        let first = keys == nil
        keys = (h, duration, curve)
        guard first else { return }
        DispatchQueue.main.async { [weak self] in self?.keysMoved() }
    }

    func keysMoved() {
        guard let (h, duration, curve) = keys else { return }
        keys = nil
        guard abs(h - keyboardH) > 0.5 else { return }
        keyboardH = h
        keyboard = (max(duration, 0.1), curve)
        tell(.keyboard(h: Float(h)))
    }

    func idle(_ touch: UITouch) -> Bool {
        guard keyboardH > 0, let hit = touch.view else { return false }
        let boxes = surfaces.values.flatMap { $0.items.values }.compactMap { ($0 as? InputItem)?.editor }
        guard let editor = boxes.first(where: { $0.isFirstResponder }) else { return false }
        var list: ScrollItem?
        var at: UIView? = hit
        while let v = at, v !== deck.view {
            if v is UIControl || v is UITextView { return false }
            if let item = v as? ItemView {
                if item.wantsTaps || (item.item?.acts ?? 0) & (Acts.tap | Acts.scrim | Acts.drag) != 0 { return false }
                if list == nil { list = item as? ScrollItem }
            }
            at = v.superview
        }
        guard list != nil || hit is SurfaceView else { return false }
        let box = editor.convert(editor.bounds, to: deck.view)
        let y = touch.location(in: deck.view).y
        if y < box.minY - 20 { return true }
        return y > box.maxY + 20 && list.map { editor.isDescendant(of: $0) } ?? false
    }

    func motionChanged() {
        tell(.still(on: UIAccessibility.isReduceMotionEnabled))
    }

    func styled() {
        let style = window.windowScene?.screen.traitCollection.userInterfaceStyle ?? deck.traitCollection.userInterfaceStyle
        tell(.dark(on: style == .dark))
    }

    var topDark: Bool {
        let chain = [root].compactMap { $0 } + stack
        for id in chain.reversed() {
            if let s = surfaces[id] { return s.dark }
        }
        return true
    }

    func surface(_ id: UInt32) -> Surface {
        if let s = surfaces[id] { return s }
        let s = Surface(id: id, stage: self)
        s.view.frame = deck.view.bounds
        s.view.isHidden = true
        deck.view.addSubview(s.view)
        surfaces[id] = s
        return s
    }

    func handle(_ c: Cmd) {
        switch c {
        case .draw(let id, let patch):
            surface(id).draw(patch)
        case .open(let id, let how, let dark, let swipe):
            open(id, how, dark, swipe)
        case .close(let id):
            close(id, user: false)
        case .root(let id, let dark):
            setRoot(id, dark)
        case .bars(let id, let dark):
            surfaces[id]?.dark = dark
            deck.setNeedsStatusBarAppearanceUpdate()
        case .scrollTo(let id, let item, let at, let ease):
            scrollTo(id, item, at, ease)
        case .blur:
            window.endEditing(true)
        case .still(let on):
            guard on != still else { break }
            still = on
            for v in surfaces.values.flatMap(\.items.values) {
                if let model = v as? ModelItem {
                    model.turn()
                } else if [.shape, .eyes, .image, .tile, .spinner].contains(v.sort), let kind = v.item?.kind {
                    v.show(kind, was: nil)
                }
            }
        case .pulled(let id):
            surfaces[id]?.items.values.compactMap { $0 as? ScrollItem }.forEach { $0.donePulling() }
        case .web(let id, let item, let step):
            (surfaces[id]?.items[item] as? WebItem)?.step(step)
        default:
            break
        }
    }

    func scrollTo(_ id: UInt32, _ item: UInt64, _ at: Float, _ ease: Bool) {
        guard let s = surfaces[id], let v = s.items[item] else { return }
        if let sc = v as? ScrollItem {
            sc.go(cg(at), animated: ease)
            return
        }
        var up = v.superview
        while let u = up, !(u is SurfaceView) {
            if let sc = u as? ScrollItem {
                let r = v.convert(v.bounds, to: sc.pane)
                let target = sc.axis == .across ? r.minX - cg(at) : r.minY - cg(at)
                sc.go(target, animated: ease)
                return
            }
            up = u.superview
        }
    }

    func take(_ sort: Sort) -> ItemView {
        if let v = pool[sort]?.popLast() { return v }
        switch sort {
        case .box: return ItemView(frame: .zero)
        case .text: return TextItem(frame: .zero)
        case .shape: return ShapeItem(frame: .zero)
        case .drawing: return DrawingItem(frame: .zero)
        case .eyes: return EyesItem(frame: .zero)
        case .image: return ImageItem(frame: .zero)
        case .tile: return TileItem(frame: .zero)
        case .toggle: return ToggleItem(frame: .zero)
        case .spinner: return SpinnerItem(frame: .zero)
        case .input: return InputItem(frame: .zero)
        case .scroll: return ScrollItem(frame: .zero)
        case .web: return WebItem(frame: .zero)
        case .camera: return CameraItem(frame: .zero)
        case .model: return ModelItem(frame: .zero)
        case .level: return LevelItem(frame: .zero)
        }
    }

    func retire(_ v: ItemView, fade: Bool) {
        if fade && !still {
            v.isUserInteractionEnabled = false
            UIView.animate(withDuration: 0.16, delay: 0, options: [.beginFromCurrentState]) {
                v.alpha = 0
            } completion: { _ in
                v.isUserInteractionEnabled = true
                self.keep(v)
            }
        } else {
            keep(v)
        }
    }

    func keep(_ v: ItemView) {
        var list: [ItemView] = [v]
        var i = 0
        while i < list.count {
            let x = list[i]
            i += 1
            for sub in x.host.subviews {
                if let k = sub as? ItemView { list.append(k) }
            }
        }
        for x in list.reversed() {
            x.removeFromSuperview()
            x.recycle()
            let reusable = x.sort != .web && x.sort != .camera && x.sort != .model
            if reusable && (pool[x.sort]?.count ?? 0) < 48 { pool[x.sort, default: []].append(x) }
        }
    }

    var chain: [UInt32] { [root].compactMap { $0 } + stack }

    func visible(_ list: [UInt32]) -> [UInt32] {
        let from = list.lastIndex { surfaces[$0].map { !$0.how.over } ?? false } ?? 0
        return Array(list[min(from, list.count)...])
    }

    func updateHidden() {
        let shown = Set(visible(chain))
        for (id, s) in surfaces {
            let hide = !shown.contains(id) && !swiping.contains(where: { $0 === s }) && !leaving.contains(where: { $0 === s })
            if s.view.isHidden != hide { s.view.isHidden = hide }
        }
    }

    func topScrolls() {
        let top = chain.last.flatMap { surfaces[$0] }
        var best: ScrollItem?
        for s in surfaces.values {
            for case let sc as ScrollItem in s.items.values {
                sc.scroll.scrollsToTop = false
                if s === top, sc.axis != .across, sc.bounds.height * sc.bounds.width > (best.map { $0.bounds.height * $0.bounds.width } ?? 0) { best = sc }
            }
        }
        best?.scroll.scrollsToTop = true
    }

    func setRoot(_ id: UInt32, _ dark: Bool) {
        let s = surface(id)
        s.how = .root
        s.dark = dark
        s.shown = true
        if !roots.contains(id) { roots.append(id) }
        root = id
        deck.view.insertSubview(s.view, at: 0)
        s.view.transform = .identity
        s.view.alpha = 1
        updateHidden()
        deck.setNeedsStatusBarAppearanceUpdate()
        topScrolls()
    }

    func open(_ id: UInt32, _ how: How, _ dark: Bool, _ swipe: Bool) {
        let s = surface(id)
        guard !stack.contains(id) else { return }
        let before = visible(chain).compactMap { surfaces[$0] }
        s.how = how
        s.dark = dark
        s.swipe = swipe
        s.shown = true
        s.asker = UIAccessibility.focusedElement(using: .notificationVoiceOver) as? UIView
        s.openedAt = CACurrentMediaTime()
        stack.append(id)
        deck.view.bringSubviewToFront(s.view)
        s.view.frame = deck.view.bounds
        s.view.isHidden = false
        s.view.accessibilityElementsHidden = false
        s.view.accessibilityViewIsModal = how.over
        if how.over && s.backdrop == nil {
            let t = UITapGestureRecognizer(target: s.view, action: #selector(SurfaceView.backdropTapped))
            t.delegate = s.view
            s.view.addGestureRecognizer(t)
            s.backdrop = t
        }
        if how == .push && swipe && s.edge == nil {
            let g = UIScreenEdgePanGestureRecognizer(target: s.view, action: #selector(SurfaceView.edgeMoved(_:)))
            g.edges = .left
            g.delegate = s.view
            s.view.addGestureRecognizer(g)
            s.edge = g
        }
        s.edge?.isEnabled = swipe
        bringIn(s, over: before)
        deck.setNeedsStatusBarAppearanceUpdate()
        topScrolls()
        UIAccessibility.post(notification: .screenChanged, argument: nil)
    }

    func corner(_ v: ItemView, in s: Surface) -> CGAffineTransform {
        let f = v.convert(v.bounds, to: s.view)
        let w = s.view.bounds.width, h = s.view.bounds.height
        let cx = (f.midX > w / 2 ? v.bounds.width / 2 : -v.bounds.width / 2)
        let cy = (f.midY > h / 2 ? v.bounds.height / 2 : -v.bounds.height / 2)
        return CGAffineTransform(translationX: cx, y: cy).scaledBy(x: 0.6, y: 0.6).translatedBy(x: -cx, y: -cy)
    }

    func away(_ s: Surface) {
        let w = s.view.bounds.width, h = s.view.bounds.height
        switch s.how {
        case .push:
            s.view.transform = CGAffineTransform(translationX: w, y: 0)
        case .cover:
            s.view.transform = CGAffineTransform(translationX: 0, y: h)
        case .sheet:
            for p in s.panels {
                let f = p.convert(p.bounds, to: s.view)
                p.lift = CGAffineTransform(translationX: 0, y: p.lift.ty + max(h - f.minY, f.height) + 24)
                p.place()
            }
            s.dim(0)
        case .side:
            for p in s.panels {
                let f = p.convert(p.bounds, to: s.view)
                p.lift = CGAffineTransform(translationX: p.lift.tx - f.maxX - 24, y: 0)
                p.place()
            }
            s.dim(0)
        case .menu:
            s.view.alpha = 0
            for p in s.pops {
                p.lift = corner(p, in: s)
                p.place()
            }
        case .root:
            break
        }
    }

    func home(_ s: Surface) {
        s.view.transform = .identity
        s.view.alpha = 1
        for p in s.panels + s.pops where p.lift != .identity {
            p.lift = .identity
            p.place()
        }
        s.dim(1)
    }

    func bringIn(_ s: Surface, over below: [Surface]) {
        guard !still, !(Stage.sudden && s.how == .cover) else {
            home(s)
            updateHidden()
            return
        }
        UIView.performWithoutAnimation {
            away(s)
            s.view.layoutIfNeeded()
        }
        let w = deck.view.bounds.width
        let lower = below.filter { $0 !== s }
        if s.how == .push {
            shade.frame = deck.view.bounds
            shade.alpha = 0
            deck.view.insertSubview(shade, belowSubview: s.view)
        }
        let (duration, damping): (TimeInterval, CGFloat) = switch s.how {
        case .menu: (0.34, 0.82)
        case .sheet, .side: (0.5, 0.9)
        default: (0.46, 1)
        }
        UIView.animate(withDuration: duration, delay: 0, usingSpringWithDamping: damping, initialSpringVelocity: 0, options: [.beginFromCurrentState, .allowUserInteraction]) {
            self.home(s)
            if s.how == .push {
                for l in lower { l.view.transform = CGAffineTransform(translationX: -w * 0.3, y: 0) }
                self.shade.alpha = 0.22
            }
        } completion: { _ in
            if s.how == .push {
                for l in lower { l.view.transform = .identity }
                if self.swiping.isEmpty { self.shade.removeFromSuperview() }
            }
            self.updateHidden()
        }
    }

    func close(_ id: UInt32, user: Bool) {
        guard let s = surfaces[id], !roots.contains(id) else { return }
        let wasTop = stack.last == id
        stack.removeAll { $0 == id }
        let shown = !s.view.isHidden
        s.view.accessibilityViewIsModal = false
        s.view.accessibilityElementsHidden = true
        if wasTop && shown && !still {
            let now = visible(chain).compactMap { surfaces[$0] }
            for n in now { n.view.isHidden = false }
            let w = deck.view.bounds.width
            if s.how == .push {
                for n in now where n.view.transform == .identity { n.view.transform = CGAffineTransform(translationX: -w * 0.3, y: 0) }
                shade.frame = deck.view.bounds
                if shade.superview == nil { shade.alpha = 0.22 }
                deck.view.insertSubview(shade, belowSubview: s.view)
            }
            s.view.isUserInteractionEnabled = false
            leaving.append(s)
            let quick = s.how == .menu
            UIView.animate(withDuration: quick ? 0.2 : 0.34, delay: 0, usingSpringWithDamping: 1, initialSpringVelocity: 0, options: [.beginFromCurrentState]) {
                self.away(s)
                if s.how == .push {
                    for n in now { n.view.transform = .identity }
                    self.shade.alpha = 0
                }
            } completion: { _ in
                self.leaving.removeAll { $0 === s }
                if s.how == .push, self.swiping.isEmpty { self.shade.removeFromSuperview() }
                self.drop(s)
            }
        } else {
            drop(s)
        }
        updateHidden()
        deck.setNeedsStatusBarAppearanceUpdate()
        topScrolls()
        if user { tell(.gone(surface: id)) }
        let back = s.asker?.window == nil ? nil : s.asker
        UIAccessibility.post(notification: .screenChanged, argument: back)
    }

    func drop(_ s: Surface) {
        guard surfaces[s.id] === s, !stack.contains(s.id), root != s.id else { return }
        s.clear(self)
        s.view.removeFromSuperview()
        surfaces[s.id] = nil
    }

    func userClosed(_ s: Surface) {
        guard stack.contains(s.id) else { return }
        window.endEditing(true)
        close(s.id, user: true)
    }

    func backSwipe(_ g: UIScreenEdgePanGestureRecognizer, _ s: Surface) {
        let w = max(deck.view.bounds.width, 1)
        let x = max(0, g.translation(in: deck.view).x)
        let p = min(x / w, 1)
        let rest = Array(chain.filter { $0 != s.id })
        let under = visible(rest).compactMap { surfaces[$0] }
        switch g.state {
        case .began:
            guard stack.last == s.id else { return }
            window.endEditing(true)
            swiping = under
            for u in under where u.view.isHidden {
                tell(.peek(surface: u.id))
            }
            if let top = under.last, !top.view.isHidden { tell(.peek(surface: top.id)) }
            for u in under {
                u.view.isHidden = false
                u.view.transform = CGAffineTransform(translationX: -w * 0.3, y: 0)
            }
            shade.frame = deck.view.bounds
            shade.alpha = 0.22
            deck.view.insertSubview(shade, belowSubview: s.view)
        case .changed:
            guard !swiping.isEmpty else { return }
            s.view.transform = CGAffineTransform(translationX: x, y: 0)
            for u in swiping { u.view.transform = CGAffineTransform(translationX: -w * 0.3 * (1 - p), y: 0) }
            shade.alpha = 0.22 * (1 - p)
        default:
            guard !swiping.isEmpty else { return }
            let v = g.velocity(in: deck.view).x
            let go = g.state == .ended && (p > 0.4 || v > 500) && v > -150
            let list = swiping
            UIView.animate(withDuration: go ? 0.28 : 0.36, delay: 0, usingSpringWithDamping: 1, initialSpringVelocity: 0, options: [.beginFromCurrentState]) {
                s.view.transform = go ? CGAffineTransform(translationX: w, y: 0) : .identity
                for u in list { u.view.transform = go ? .identity : CGAffineTransform(translationX: -w * 0.3, y: 0) }
                self.shade.alpha = go ? 0 : 0.22
            } completion: { _ in
                self.swiping = []
                for u in list { u.view.transform = .identity }
                self.shade.removeFromSuperview()
                if go {
                    let mine = self.stack.contains(s.id)
                    self.stack.removeAll { $0 == s.id }
                    self.drop(s)
                    self.updateHidden()
                    self.deck.setNeedsStatusBarAppearanceUpdate()
                    self.topScrolls()
                    if mine { self.tell(.gone(surface: s.id)) }
                } else {
                    self.updateHidden()
                }
            }
        }
    }
}
