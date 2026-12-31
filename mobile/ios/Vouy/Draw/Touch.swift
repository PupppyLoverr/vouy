import UIKit

final class SwipeTray: UIView {
    var cells: [UIView] = []
    var tapped: ((Int) -> Void)?

    func fill(_ list: [SwipeView]) {
        cells.forEach { $0.removeFromSuperview() }
        cells = list.enumerated().map { i, s in
            let cell = UIView()
            cell.backgroundColor = uiColor(s.color)
            cell.tag = i
            let icon = CAShapeLayer()
            icon.name = "icon"
            if let shape = Shapes.all[s.shape] {
                let box = CGSize(width: 22, height: 22)
                let t = fitted(shape, in: box)
                let p = CGMutablePath()
                for (k, path) in Shapes.paths(shape).enumerated() {
                    let st = shape.strokes[k]
                    p.addPath(path, transform: t)
                    icon.lineWidth = cg(st.width) * t.a
                    icon.fillColor = st.fill == .none ? nil : UIColor.white.cgColor
                    icon.strokeColor = st.line == .none ? nil : UIColor.white.cgColor
                    icon.lineCap = st.round ? .round : .butt
                    icon.lineJoin = st.round ? .round : .miter
                }
                icon.path = p
                icon.bounds = CGRect(origin: .zero, size: box)
            }
            cell.layer.addSublayer(icon)
            let label = UILabel()
            label.tag = 7
            label.text = s.label
            label.font = Fonts.font(.medium, 12)
            label.textColor = .white
            label.textAlignment = .center
            cell.addSubview(label)
            cell.isAccessibilityElement = true
            cell.accessibilityLabel = s.label
            cell.accessibilityTraits = .button
            cell.addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(hit(_:))))
            addSubview(cell)
            return cell
        }
    }

    @objc func hit(_ g: UITapGestureRecognizer) {
        if let i = g.view?.tag { tapped?(i) }
    }

    func reveal(_ open: CGFloat) {
        guard !cells.isEmpty else { return }
        let w = open / CGFloat(cells.count)
        for (i, cell) in cells.enumerated() {
            cell.frame = CGRect(x: bounds.width - open + CGFloat(i) * w, y: 0, width: w, height: bounds.height)
            let mid = CGPoint(x: w / 2, y: bounds.height / 2)
            if let icon = cell.layer.sublayers?.first(where: { $0.name == "icon" }) {
                icon.position = CGPoint(x: mid.x, y: mid.y - 9)
            }
            cell.viewWithTag(7)?.frame = CGRect(x: 0, y: mid.y + 6, width: w, height: 16)
        }
    }
}

extension ItemView {
    func arm(_ a: UInt32) {
        let pressing = a & (Acts.tap | Acts.scrim | Acts.hold) != 0 || wantsTaps
        if pressing && press == nil {
            let p = Press(target: self, action: #selector(ItemView.pressed))
            p.delegate = self
            p.cancelsTouchesInView = false
            p.lit = { [weak self] on in self?.glow(on) }
            addGestureRecognizer(p)
            press = p
        }
        press?.isEnabled = pressing
        press?.glow = a & Acts.quiet == 0 && a & Acts.scrim == 0 && a & (Acts.tap | Acts.hold) != 0

        let holding = a & Acts.hold != 0
        if holding && holdG == nil {
            let g = UILongPressGestureRecognizer(target: self, action: #selector(held(_:)))
            g.minimumPressDuration = 0.45
            g.delegate = self
            addGestureRecognizer(g)
            holdG = g
        }
        holdG?.isEnabled = holding

        let dragging = a & Acts.drag != 0
        if dragging && dragG == nil {
            let g = UIPanGestureRecognizer(target: self, action: #selector(dragged(_:)))
            g.delegate = self
            g.maximumNumberOfTouches = 1
            addGestureRecognizer(g)
            dragG = g
        }
        dragG?.isEnabled = dragging

        let pinching = a & Acts.pinch != 0
        if pinching && pinchG == nil {
            let p = UIPinchGestureRecognizer(target: self, action: #selector(pinched(_:)))
            p.delegate = self
            addGestureRecognizer(p)
            pinchG = p
            let r = UIRotationGestureRecognizer(target: self, action: #selector(pinched(_:)))
            r.delegate = self
            addGestureRecognizer(r)
            turnG = r
        }
        pinchG?.isEnabled = pinching
        turnG?.isEnabled = pinching

        let swiping = a & Acts.swipe != 0
        if swiping && swipeG == nil {
            let g = UIPanGestureRecognizer(target: self, action: #selector(swiped(_:)))
            g.delegate = self
            addGestureRecognizer(g)
            swipeG = g
        }
        swipeG?.isEnabled = swiping

        let panel = a & Acts.panel != 0
        if panel && panelG == nil {
            let g = UIPanGestureRecognizer(target: self, action: #selector(panelMoved(_:)))
            g.delegate = self
            addGestureRecognizer(g)
            panelG = g
        }
        panelG?.isEnabled = panel
        isUserInteractionEnabled = true
    }

    func tapNow() {
        guard let n = item, let s = surface, !s.fresh else { return }
        if swipeX != 0 {
            closeTray()
            return
        }
        if n.acts & Acts.scrim != 0 && n.acts & Acts.tap == 0 {
            s.dismissByUser()
            return
        }
        guard n.acts & Acts.tap != 0 else { return }
        if n.role == .link || n.role == .header, case .text = n.kind, let p = press?.spot {
            s.did(n.id, .tapAt(x: Float(p.x), y: Float(p.y)))
        } else {
            s.did(n.id, .tap)
        }
    }

    @objc func held(_ g: UILongPressGestureRecognizer) {
        guard g.state == .began, let n = item else { return }
        press?.drop()
        surface?.did(n.id, .hold)
    }

    func phase(_ g: UIGestureRecognizer) -> Phase {
        switch g.state {
        case .began: .start
        case .changed: .move
        case .ended: .end
        default: .cancel
        }
    }

    @objc func dragged(_ g: UIPanGestureRecognizer) {
        guard let n = item else { return }
        let p = g.location(in: self)
        let t = g.translation(in: surface?.view ?? superview)
        let d = Drag(phase: phase(g), x: Float(p.x), y: Float(p.y), dx: Float(t.x), dy: Float(t.y), w: n.w, h: n.h, zoom: 1, turn: 0)
        surface?.move(n.id, .drag(drag: d), live: g.state == .changed)
    }

    @objc func pinched(_ g: UIGestureRecognizer) {
        guard let n = item else { return }
        if g === turnG, let p = pinchG, p.state == .began || p.state == .changed {
            if g.state == .changed { pinched(p) }
            return
        }
        if g === pinchG, let r = turnG, g.state == .ended || g.state == .cancelled, r.state == .began || r.state == .changed { return }
        let p = g.location(in: self)
        let zoom = Float(pinchG?.scale ?? 1)
        let turn = Float((turnG?.rotation ?? 0) * 180 / .pi)
        let d = Drag(phase: phase(g), x: Float(p.x), y: Float(p.y), dx: 0, dy: 0, w: n.w, h: n.h, zoom: zoom, turn: turn)
        surface?.move(n.id, .pinch(drag: d), live: g.state == .changed)
    }

    var trayWidth: CGFloat { CGFloat(item?.swipes.count ?? 0) * 76 }

    func makeTray() -> SwipeTray? {
        if let tray { return tray }
        guard let n = item, !n.swipes.isEmpty, let parent = superview else { return nil }
        let t = SwipeTray()
        t.clipsToBounds = true
        t.layer.cornerRadius = layer.cornerRadius
        t.fill(n.swipes)
        t.tapped = { [weak self] i in self?.swipeChose(i) }
        parent.insertSubview(t, belowSubview: self)
        tray = t
        return t
    }

    func layTray() {
        guard let t = tray else { return }
        t.frame = CGRect(x: center.x - bounds.width / 2, y: center.y - bounds.height / 2, width: bounds.width, height: bounds.height)
        t.reveal(max(-swipeX, 0))
    }

    func swipeChose(_ i: Int) {
        guard let n = item else { return }
        closeTray()
        surface?.did(n.id, .swipe(n: UInt8(clamping: i)))
    }

    func closeTray() {
        UIView.animate(withDuration: 0.3, delay: 0, usingSpringWithDamping: 1, initialSpringVelocity: 0, options: [.beginFromCurrentState]) {
            self.swipeX = 0
            self.place()
            self.layTray()
        } completion: { _ in
            if self.swipeX == 0 { self.dropTray() }
        }
    }

    func dropTray() {
        tray?.removeFromSuperview()
        tray = nil
        if swipeX != 0 {
            swipeX = 0
            place()
        }
        layer.backgroundColor = plainBack
    }

    @objc func swiped(_ g: UIPanGestureRecognizer) {
        guard let n = item, !n.swipes.isEmpty else { return }
        let full = trayWidth
        switch g.state {
        case .began:
            _ = makeTray()
            panelFrom = swipeX
            if item?.look == nil || item?.look?.fill == Fill.none {
                layer.backgroundColor = (surface?.dark ?? true) ? UIColor.black.cgColor : UIColor.white.cgColor
            }
        case .changed:
            var x = panelFrom + g.translation(in: superview).x
            if x > 0 { x = 0 }
            if -x > full { x = -full - (-x - full) * 0.45 }
            swipeX = x
            place()
            layTray()
        default:
            let v = g.velocity(in: superview).x
            let wide = -swipeX
            if g.state == .ended && wide > bounds.width * 0.62 {
                UIView.animate(withDuration: 0.2) {
                    self.swipeX = -self.bounds.width
                    self.place()
                    self.layTray()
                } completion: { _ in self.swipeChose(0) }
            } else if g.state == .ended && (wide > full * 0.5 || v < -500) && v < 300 {
                UIView.animate(withDuration: 0.35, delay: 0, usingSpringWithDamping: 0.9, initialSpringVelocity: 0, options: [.beginFromCurrentState]) {
                    self.swipeX = -full
                    self.place()
                    self.layTray()
                }
            } else {
                closeTray()
            }
        }
    }

    var sideways: Bool { surface?.how == .side }

    @objc func panelMoved(_ g: UIPanGestureRecognizer) {
        guard let s = surface else { return }
        let t = g.translation(in: superview)
        let v = g.velocity(in: superview)
        let extent = max(sideways ? bounds.width : bounds.height, 1)
        switch g.state {
        case .began, .changed:
            if sideways {
                let x = t.x > 0 ? t.x / 5 : t.x
                lift = CGAffineTransform(translationX: x, y: 0)
                s.dim(1 - max(-x, 0) / extent)
            } else {
                let y = t.y < 0 ? t.y / 5 : t.y
                lift = CGAffineTransform(translationX: 0, y: y)
                s.dim(1 - max(y, 0) / extent)
            }
            place()
        default:
            let gone = sideways ? (-t.x > extent * 0.35 || v.x < -700) : (t.y > extent * 0.28 || v.y > 800)
            if g.state == .ended && gone {
                s.dismissByUser()
            } else {
                UIView.animate(withDuration: 0.45, delay: 0, usingSpringWithDamping: 0.85, initialSpringVelocity: 0, options: [.beginFromCurrentState, .allowUserInteraction]) {
                    self.lift = .identity
                    self.place()
                    s.dim(1)
                }
            }
        }
    }

    func scrolledInside(_ g: UIGestureRecognizer) -> Bool {
        var v = hitTest(g.location(in: self), with: nil)
        while let view = v, view !== self {
            if let sv = view as? UIScrollView, sv.contentOffset.y > 0.5 || sv.contentSize.width > sv.bounds.width + 1 && sideways { return true }
            v = view.superview
        }
        return false
    }

    func shouldStart(_ g: UIGestureRecognizer) -> Bool {
        if g === panelG, let p = panelG {
            let v = p.velocity(in: self)
            let ok = sideways ? (v.x < 0 && abs(v.x) > abs(v.y)) : (v.y > 0 && abs(v.y) > abs(v.x))
            return ok && !scrolledInside(g)
        }
        if g === swipeG, let p = swipeG {
            let v = p.velocity(in: self)
            return abs(v.x) > abs(v.y) * 1.2 && (v.x < 0 || swipeX < 0)
        }
        return true
    }

    func gestureRecognizer(_ g: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
        guard g === press else { return true }
        var v: UIView? = touch.view
        while let view = v {
            if view is UIControl || view is UITextView { return false }
            if let item = view as? ItemView, item.press?.isEnabled == true { return item === self }
            v = view.superview
        }
        return true
    }

    func gestureRecognizer(_ g: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool {
        (g === pinchG && other === turnG) || (g === turnG && other === pinchG)
    }
}
