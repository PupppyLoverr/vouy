import UIKit

enum Acts {
    static let tap: UInt32 = 1
    static let hold: UInt32 = 2
    static let drag: UInt32 = 4
    static let swipe: UInt32 = 8
    static let panel: UInt32 = 16
    static let scrim: UInt32 = 32
    static let pop: UInt32 = 64
    static let quiet: UInt32 = 128
    static let pinch: UInt32 = 256
    static let touchy: UInt32 = tap | hold | drag | swipe | panel | scrim | pinch
}

enum Sort: Hashable {
    case box, text, shape, drawing, eyes, image, tile, toggle, spinner, input, scroll, web, camera, model, level
}

extension Kind {
    var sort: Sort {
        switch self {
        case .box: .box
        case .text: .text
        case .shape: .shape
        case .drawing: .drawing
        case .eyes: .eyes
        case .image: .image
        case .tile: .tile
        case .toggle: .toggle
        case .spinner: .spinner
        case .input: .input
        case .scroll: .scroll
        case .web: .web
        case .camera: .camera
        case .model: .model
        case .level: .level
        }
    }
}

final class Clipper: UIView {
    override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        let hit = super.hitTest(point, with: event)
        return hit === self ? nil : hit
    }
}

final class Press: UIGestureRecognizer {
    var glow = true
    var lit: ((Bool) -> Void)?
    var spot: CGPoint?
    private var start = CGPoint.zero
    private var shown = false

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
        guard touches.count == 1, numberOfTouches <= 1, let t = touches.first else {
            state = .failed
            return
        }
        start = t.location(in: view?.window)
        if glow { perform(#selector(light), with: nil, afterDelay: 0.07) }
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent) {
        guard let t = touches.first else { return }
        let p = t.location(in: view?.window)
        if hypot(p.x - start.x, p.y - start.y) > 12 { state = .failed }
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) {
        guard state == .possible else { return }
        if let t = touches.first { spot = t.location(in: view) }
        if glow && !shown { light() }
        state = .ended
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent) {
        state = .failed
    }

    func drop() {
        if state == .possible { state = .failed }
    }

    @objc func light() {
        guard !shown else { return }
        shown = true
        lit?(true)
    }

    override func reset() {
        super.reset()
        spot = nil
        NSObject.cancelPreviousPerformRequests(withTarget: self, selector: #selector(light), object: nil)
        if shown {
            shown = false
            lit?(false)
        }
    }
}

class ItemView: UIView, UIGestureRecognizerDelegate {
    var ours: [UIAccessibilityCustomAction] = []
    var item: Item?
    weak var surface: Surface?
    var slots: [UIView?] = [nil, nil, nil, nil, nil]
    var shades: [CALayer] = []
    var rounding = false
    var solidPath = false
    var wordless = false
    var baseAlpha: CGFloat = 1
    var glowing = false
    var swipeX: CGFloat = 0
    var lift = CGAffineTransform.identity
    var press: Press?
    var holdG: UILongPressGestureRecognizer?
    var dragG: UIPanGestureRecognizer?
    var pinchG: UIPinchGestureRecognizer?
    var turnG: UIRotationGestureRecognizer?
    var swipeG: UIPanGestureRecognizer?
    var panelG: UIPanGestureRecognizer?
    var tray: SwipeTray?
    var panelFrom: CGFloat = 0

    var sort: Sort { .box }
    var host: UIView { slots[4] ?? self }
    var acts: UInt32 { item?.acts ?? 0 }
    var catches: Bool { acts & Acts.touchy != 0 }
    var spoken: String? { nil }
    var still: Bool { surface?.stage?.still ?? false }

    override init(frame: CGRect) {
        super.init(frame: frame)
        isOpaque = false
        layer.allowsGroupOpacity = false
    }

    required init?(coder: NSCoder) {
        nil
    }

    func set(_ n: Item) {
        let was = item
        item = n
        let size = CGSize(width: cg(n.w), height: cg(n.h))
        let sized = was.map { $0.w != n.w || $0.h != n.h } ?? true
        if bounds.size != size { bounds = CGRect(origin: .zero, size: size) }
        let mid = CGPoint(x: cg(n.x) + size.width / 2, y: cg(n.y) + size.height / 2)
        if center != mid { center = mid }
        if was == nil || was?.look != n.look {
            dress(n.look ?? plainLook())
        } else if sized {
            redress()
        }
        if was == nil || was?.kind != n.kind || sized { show(n.kind, was: was?.kind) }
        if was == nil || was?.acts != n.acts { arm(n.acts) }
        if was == nil || was?.label != n.label || was?.role != n.role || was?.value != n.value || was?.on != n.on || was?.kind != n.kind || was?.swipes != n.swipes || was?.acts != n.acts {
            speak(n)
        }
        if was?.swipes != n.swipes, tray != nil { dropTray() }
        if let tray, let superview {
            if tray.superview !== superview { superview.insertSubview(tray, belowSubview: self) }
            layTray()
        }
    }

    func show(_ kind: Kind, was: Kind?) {}

    var wantsTaps: Bool { false }

    @objc func pressed() {
        tapNow()
    }

    override func gestureRecognizerShouldBegin(_ g: UIGestureRecognizer) -> Bool {
        shouldStart(g)
    }

    func recycle() {
        item = nil
        surface = nil
        lift = .identity
        swipeX = 0
        transform = .identity
        alpha = 1
        glowing = false
        dropTray()
        layer.removeAllAnimations()
        for g in gestureRecognizers ?? [] { g.isEnabled = false }
        isAccessibilityElement = false
        accessibilityLabel = nil
        accessibilityCustomActions = nil
        wordless = false
    }

    func tappableKid() -> Bool {
        for case let kid as ItemView in host.subviews {
            if kid.acts & (Acts.tap | Acts.touchy) != 0 || kid is InputItem || kid.tappableKid() { return true }
        }
        return false
    }

    override var isAccessibilityElement: Bool {
        get { wordless ? !tappableKid() : super.isAccessibilityElement }
        set { super.isAccessibilityElement = newValue }
    }

    override var accessibilityLabel: String? {
        get {
            if let own = super.accessibilityLabel { return own }
            guard wordless else { return nil }
            var words: [String] = []
            gather(&words, skipping: self)
            return words.isEmpty ? nil : words.joined(separator: ", ")
        }
        set { super.accessibilityLabel = newValue }
    }

    func place() {
        var t = lift
        if swipeX != 0 { t = t.translatedBy(x: swipeX, y: 0) }
        if let l = item?.look, l.turn != 0 || l.zoomX != 1 || l.zoomY != 1 {
            t = t.rotated(by: cg(l.turn) * .pi / 180).scaledBy(x: cg(l.zoomX), y: cg(l.zoomY))
        }
        if transform != t { transform = t }
    }

    func slot(_ i: Int, _ v: UIView?) {
        let old = slots[i]
        if old === v { return }
        old?.removeFromSuperview()
        slots[i] = v
        guard let v else { return }
        v.frame = bounds
        v.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        let at = slots[0..<i].filter { $0 != nil }.count
        insertSubview(v, at: at)
    }

    func dress(_ l: Look) {
        layer.backgroundColor = nil
        let c = l.corners
        let all = [c.tl, c.tr, c.br, c.bl]
        let big = all.max() ?? 0
        let used = all.filter { $0 > 0 }
        rounding = false
        if used.isEmpty {
            layer.cornerRadius = 0
            layer.maskedCorners = [.layerMinXMinYCorner, .layerMaxXMinYCorner, .layerMinXMaxYCorner, .layerMaxXMaxYCorner]
        } else if used.allSatisfy({ $0 == big }) {
            layer.cornerRadius = cg(big)
            var m: CACornerMask = []
            if c.tl > 0 { m.insert(.layerMinXMinYCorner) }
            if c.tr > 0 { m.insert(.layerMaxXMinYCorner) }
            if c.br > 0 { m.insert(.layerMaxXMaxYCorner) }
            if c.bl > 0 { m.insert(.layerMinXMaxYCorner) }
            layer.maskedCorners = m
        } else {
            layer.cornerRadius = 0
            rounding = true
        }

        var paint: UIView?
        solidPath = false
        let light = !(surface?.dark ?? true)
        switch l.fill {
        case .none:
            break
        case .solid(let color):
            if l.blur > 0 {
                let g = (slots[0] as? GlassView) ?? GlassView()
                g.set(tint: color, blur: l.blur, rim: false, light: light, lively: false, glass: false)
                paint = g
            } else if rounding && !l.clip && l.fade == nil {
                let v = (slots[0] as? PathView) ?? PathView()
                v.isUserInteractionEnabled = false
                v.shape.fillColor = cgColor(color)
                v.shape.strokeColor = nil
                v.shape.lineDashPattern = nil
                v.shape.fillRule = .nonZero
                v.make = { r in roundRect(r, c) }
                v.setNeedsLayout()
                solidPath = true
                paint = v
            } else {
                layer.backgroundColor = cgColor(color)
            }
        case .linear, .radial:
            let g = (slots[0] as? GradientView) ?? GradientView()
            g.isUserInteractionEnabled = false
            g.frame = bounds
            g.set(l.fill)
            paint = g
        case .glass(let tint, let blur, let rim, let glassLight):
            let g = (slots[0] as? GlassView) ?? GlassView()
            g.set(tint: tint, blur: blur, rim: rim, light: glassLight, lively: acts & Acts.tap != 0, glass: true)
            paint = g
        }
        if paint == nil && l.blur > 0 {
            let g = (slots[0] as? GlassView) ?? GlassView()
            g.set(tint: 0, blur: l.blur, rim: false, light: light, lively: false, glass: false)
            paint = g
        }
        slot(0, paint)
        if let p = paint, !solidPath { round(p, l.corners) }

        var edgeView: UIView?
        layer.borderWidth = 0
        if let e = l.edge {
            let even = e.top == e.right && e.top == e.bottom && e.top == e.left
            if even && !e.dashed && !rounding {
                layer.borderWidth = cg(e.top)
                layer.borderColor = cgColor(e.color)
            } else {
                let v = (slots[2] as? PathView) ?? PathView()
                v.isUserInteractionEnabled = false
                let corners = l.corners
                if e.dashed {
                    let w = cg(max(e.top, e.left))
                    v.shape.fillColor = nil
                    v.shape.strokeColor = cgColor(e.color)
                    v.shape.lineWidth = w
                    v.shape.lineDashPattern = [NSNumber(value: Double(w * 3)), NSNumber(value: Double(w * 2))]
                    v.shape.fillRule = .nonZero
                    v.make = { r in roundRect(r.insetBy(dx: w / 2, dy: w / 2), grown(corners, by: -Float(w / 2))) }
                } else {
                    v.shape.strokeColor = nil
                    v.shape.lineDashPattern = nil
                    v.shape.fillColor = cgColor(e.color)
                    v.shape.fillRule = .evenOdd
                    v.make = { r in
                        let p = CGMutablePath()
                        p.addPath(roundRect(r, corners))
                        let inner = CGRect(x: r.minX + cg(e.left), y: r.minY + cg(e.top), width: r.width - cg(e.left + e.right), height: r.height - cg(e.top + e.bottom))
                        if inner.width > 0 && inner.height > 0 { p.addPath(roundRect(inner, grown(corners, by: -max(e.top, e.left)))) }
                        return p
                    }
                }
                edgeView = v
            }
        }
        slot(2, edgeView)
        edgeView?.setNeedsLayout()

        let outer = l.shadows.filter { !$0.inset }
        let inner = l.shadows.filter { $0.inset }
        if let s = outer.last {
            layer.shadowColor = solid(s.color)
            layer.shadowOpacity = alphaOf(s.color)
            layer.shadowOffset = CGSize(width: cg(s.x), height: cg(s.y))
            layer.shadowRadius = cg(s.blur) / 2
        } else {
            layer.shadowOpacity = 0
            layer.shadowPath = nil
        }
        shades.forEach { $0.removeFromSuperlayer() }
        shades = outer.dropLast().map { s in
            let shade = CALayer()
            shade.shadowColor = solid(s.color)
            shade.shadowOpacity = alphaOf(s.color)
            shade.shadowOffset = CGSize(width: cg(s.x), height: cg(s.y))
            shade.shadowRadius = cg(s.blur) / 2
            shade.mask = CAShapeLayer()
            layer.insertSublayer(shade, at: 0)
            return shade
        }
        if inner.isEmpty {
            slot(1, nil)
        } else {
            let v = (slots[1] as? InsetView) ?? InsetView()
            v.isUserInteractionEnabled = false
            v.set(inner, l.corners)
            slot(1, v)
            round(v, l.corners)
        }

        baseAlpha = cg(l.opacity)
        alpha = glowing ? baseAlpha * 0.55 : baseAlpha

        let clipKids = l.clip && !outer.isEmpty
        if l.clip && !clipKids {
            clipsToBounds = true
        } else {
            clipsToBounds = false
        }
        if clipKids {
            if slots[4] == nil {
                let c = Clipper()
                c.clipsToBounds = true
                slot(4, c)
                for v in subviews where v is ItemView { c.addSubview(v) }
            }
            if let c4 = slots[4] {
                c4.layer.cornerRadius = layer.cornerRadius
                c4.layer.maskedCorners = layer.maskedCorners
            }
        } else if let c4 = slots[4] {
            slots[4] = nil
            for v in c4.subviews where v is ItemView { addSubview(v) }
            c4.removeFromSuperview()
        }
        place()
        redress()
    }

    var plainBack: CGColor? {
        guard let l = item?.look, case .solid(let c) = l.fill, l.blur == 0, !solidPath else { return nil }
        return cgColor(c)
    }

    func round(_ v: UIView, _ c: Corners) {
        v.clipsToBounds = true
        v.layer.cornerRadius = layer.cornerRadius
        v.layer.maskedCorners = layer.maskedCorners
        if rounding {
            let m = (v.layer.mask as? CAShapeLayer) ?? CAShapeLayer()
            m.path = roundRect(bounds, c)
            v.layer.mask = m
        } else {
            v.layer.mask = nil
        }
    }

    func redress() {
        let l = item?.look ?? plainLook()
        let box = bounds
        if layer.shadowOpacity > 0, let s = l.shadows.last(where: { !$0.inset }) {
            let sp = cg(s.spread)
            layer.shadowPath = roundRect(box.insetBy(dx: -sp, dy: -sp), grown(l.corners, by: s.spread))
        }
        let extra = Array(l.shadows.filter { !$0.inset }.dropLast())
        for (shade, s) in zip(shades, extra) {
            let sp = cg(s.spread)
            shade.frame = box
            shade.shadowPath = roundRect(box.insetBy(dx: -sp, dy: -sp), grown(l.corners, by: s.spread))
            let reach = cg(s.blur) * 2 + abs(cg(s.x)) + abs(cg(s.y)) + sp + 4
            let m = CGMutablePath()
            m.addRect(box.insetBy(dx: -reach, dy: -reach))
            m.addPath(roundRect(box, l.corners))
            if let mask = shade.mask as? CAShapeLayer {
                mask.frame = box
                mask.fillRule = .evenOdd
                mask.path = m
            }
        }
        var mask: CALayer?
        if let f = l.fade {
            mask = fadeMask(f, box.size)
        } else if rounding && l.clip {
            let m = CAShapeLayer()
            m.path = roundRect(box, l.corners)
            mask = m
        }
        if mask != nil || layer.mask != nil { layer.mask = mask }
        if let p = slots[0], rounding, !solidPath { round(p, l.corners) }
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        if item != nil { redress() }
    }

    override var accessibilityCustomActions: [UIAccessibilityCustomAction]? {
        get {
            var all = ours
            var up = superview
            while let v = up {
                if let around = v as? ItemView, !around.isAccessibilityElement { all += around.ours }
                up = v.superview
            }
            return all.isEmpty ? nil : all
        }
        set { ours = newValue ?? [] }
    }

    override func accessibilityIncrement() {
        slide(0.1)
    }

    override func accessibilityDecrement() {
        slide(-0.1)
    }

    func slide(_ by: Float) {
        guard let n = item, n.role == .slider, let now = Float(n.value.replacingOccurrences(of: "%", with: "")) else { return }
        let to = min(max(now / 100 + by, 0), 1)
        let x = to * max(n.w - 28, 1) + 14
        surface?.did(n.id, .drag(drag: Drag(phase: .end, x: x, y: n.h / 2, dx: 0, dy: 0, w: n.w, h: n.h, zoom: 1, turn: 0)))
    }

    func speak(_ n: Item) {
        let words = n.label.isEmpty ? spoken : n.label
        let element = !n.label.isEmpty || n.role != .none || (spoken != nil && n.acts & Acts.touchy == 0) || n.acts & Acts.tap != 0
        wordless = words == nil && n.acts & Acts.tap != 0
        isAccessibilityElement = element && words != nil
        accessibilityLabel = words
        accessibilityValue = n.value.isEmpty ? nil : n.value
        var traits: UIAccessibilityTraits = []
        switch n.role {
        case .button, .tab: traits.insert(.button)
        case .link: traits.insert(.link)
        case .header: traits.insert(.header)
        case .switch: traits.formUnion([.button, .toggleButton])
        case .image: traits.insert(.image)
        case .text: traits.insert(.staticText)
        case .slider: traits.insert(.adjustable)
        case .field: break
        case .none:
            if n.acts & Acts.tap != 0 { traits.insert(.button) } else if spoken != nil { traits.insert(.staticText) }
        }
        if n.on { traits.insert(.selected) }
        accessibilityTraits = traits
        var more: [UIAccessibilityCustomAction] = n.swipes.enumerated().map { i, s in
            UIAccessibilityCustomAction(name: s.label) { [weak self] _ in
                self?.swipeChose(i)
                return true
            }
        }
        for (i, name) in n.more.enumerated() {
            more.append(UIAccessibilityCustomAction(name: name) { [weak self] _ in
                guard let self, let id = self.item?.id else { return false }
                self.surface?.did(id, .more(n: UInt8(clamping: i)))
                return true
            })
        }
        if n.acts & Acts.hold != 0 {
            more.append(UIAccessibilityCustomAction(name: "More") { [weak self] _ in
                guard let self, let id = self.item?.id else { return false }
                self.surface?.did(id, .hold)
                return true
            })
        }
        accessibilityCustomActions = more
    }

    override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        guard !isHidden, alpha > 0.01, isUserInteractionEnabled else { return nil }
        let inside = self.point(inside: point, with: event)
        if clipsToBounds && !inside { return nil }
        for sub in subviews.reversed() where !sub.isHidden && sub.isUserInteractionEnabled {
            if let hit = sub.hitTest(convert(point, to: sub), with: event) { return hit }
        }
        return inside && catches ? self : nil
    }

    override func accessibilityActivate() -> Bool {
        guard acts & (Acts.tap | Acts.scrim) != 0 || wantsTaps else { return false }
        pressed()
        return true
    }

    func glow(_ on: Bool) {
        glowing = on
        let target = on ? baseAlpha * 0.55 : baseAlpha
        UIView.animate(withDuration: on ? 0.08 : 0.24, delay: 0, options: [.beginFromCurrentState, .allowUserInteraction]) {
            self.alpha = target
        }
    }
}
