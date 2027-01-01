import UIKit

extension How {
    var over: Bool { self == .sheet || self == .menu || self == .side }
}

final class SurfaceView: UIView, UIGestureRecognizerDelegate {
    weak var surface: Surface?

    override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        guard !isHidden, isUserInteractionEnabled, alpha > 0.01 else { return nil }
        for sub in subviews.reversed() where !sub.isHidden && sub.isUserInteractionEnabled {
            if let hit = sub.hitTest(convert(point, to: sub), with: event) { return hit }
        }
        return self.point(inside: point, with: event) ? self : nil
    }

    override func accessibilityPerformEscape() -> Bool {
        guard let s = surface, s.how.over || (s.how == .push && s.swipe) else { return false }
        s.dismissByUser()
        return true
    }

    @objc func backdropTapped() {
        guard let s = surface, !s.fresh else { return }
        s.dismissByUser()
    }

    @objc func edgeMoved(_ g: UIScreenEdgePanGestureRecognizer) {
        guard let s = surface else { return }
        s.stage?.backSwipe(g, s)
    }

    func gestureRecognizer(_ g: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
        if g is UIScreenEdgePanGestureRecognizer { return true }
        return touch.view === self
    }
}

@MainActor final class Surface {
    let id: UInt32
    weak var stage: Stage?
    let view = SurfaceView()
    var items: [UInt64: ItemView] = [:]
    var how: How = .push
    var dark = true {
        didSet { view.overrideUserInterfaceStyle = dark ? .dark : .light }
    }
    var swipe = true
    var shown = false
    weak var asker: UIView?
    var openedAt: CFTimeInterval = 0
    var fresh: Bool { CACurrentMediaTime() - openedAt < 0.3 }
    var pending: Patch?
    var edge: UIScreenEdgePanGestureRecognizer?
    var backdrop: UITapGestureRecognizer?

    init(id: UInt32, stage: Stage) {
        self.id = id
        self.stage = stage
        view.surface = self
        view.backgroundColor = .clear
        view.overrideUserInterfaceStyle = .dark
        view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    }

    func did(_ item: UInt64, _ what: Did) {
        stage?.tell(.did(surface: id, item: item, what: what))
    }

    func move(_ item: UInt64, _ what: Did, live: Bool) {
        let key = "\(id)/\(item)/m"
        if live {
            stage?.soon(key, .did(surface: id, item: item, what: what))
        } else {
            stage?.flushSoon(key)
            did(item, what)
        }
    }

    func roll(_ item: UInt64, _ at: Float, hand: Bool) {
        stage?.soon("\(id)/\(item)/r", .did(surface: id, item: item, what: .roll(at: at, hand: hand)))
    }

    func dismissByUser() {
        stage?.userClosed(self)
    }

    var panels: [ItemView] { items.values.filter { $0.acts & Acts.panel != 0 } }
    var scrims: [ItemView] { items.values.filter { $0.acts & Acts.scrim != 0 } }
    var pops: [ItemView] { items.values.filter { $0.acts & Acts.pop != 0 } }

    func dim(_ k: CGFloat) {
        for v in scrims { v.alpha = v.baseAlpha * min(max(k, 0), 1) }
    }

    func draw(_ p: Patch) {
        Shapes.keep(p.shapes)
        pending = p
        switch p.ease {
        case .none:
            applyPending()
        case .quick:
            UIView.animate(withDuration: 0.24, delay: 0, options: [.curveEaseOut, .beginFromCurrentState, .allowUserInteraction]) {
                self.applyPending()
            }
        case .spring:
            UIView.animate(withDuration: 0.5, delay: 0, usingSpringWithDamping: 0.86, initialSpringVelocity: 0, options: [.beginFromCurrentState, .allowUserInteraction]) {
                self.applyPending()
            }
        case .keyboard:
            let (d, o) = stage?.keyboard ?? (0.25, .curveEaseInOut)
            UIView.animate(withDuration: d, delay: 0, options: [o, .beginFromCurrentState, .allowUserInteraction]) {
                self.applyPending()
            }
        }
    }

    func applyPending() {
        guard let p = pending, let stage else { return }
        pending = nil
        let gone = Set(p.gone)
        var tops: [ItemView] = []
        for id in p.gone {
            guard let v = items.removeValue(forKey: id) else { continue }
            if let parent = v.item?.parent, gone.contains(parent) { continue }
            tops.append(v)
        }
        var scrolls = false
        for n in p.put {
            put(n, stage)
            if n.kind.sort == .scroll { scrolls = true }
        }
        if let order = p.order { reorder(order) }
        for nd in p.nudges { (items[nd.id] as? ScrollItem)?.nudge(nd.by) }
        for v in tops { stage.retire(v, fade: p.ease != .none) }
        if scrolls { stage.topScrolls() }
    }

    func put(_ n: Item, _ stage: Stage) {
        let sort = n.kind.sort
        if let v = items[n.id], v.sort == sort {
            v.set(n)
            attach(v, n)
            return
        }
        let v = stage.take(sort)
        v.surface = self
        let old = items[n.id]
        UIView.performWithoutAnimation {
            v.set(n)
            attach(v, n)
            if let old {
                for k in old.host.subviews where k is ItemView { v.host.addSubview(k) }
                if let sup = old.superview, sup === v.superview { sup.insertSubview(v, aboveSubview: old) }
            }
        }
        if let old { stage.retire(old, fade: false) }
        items[n.id] = v
    }

    func host(_ parent: UInt64) -> UIView {
        parent == 0 ? view : (items[parent]?.host ?? view)
    }

    func attach(_ v: ItemView, _ n: Item) {
        let h = host(n.parent)
        if v.superview !== h { h.addSubview(v) }
    }

    func reorder(_ order: [UInt64]) {
        var groups: [UInt64: [ItemView]] = [:]
        var parents: [UInt64] = []
        for id in order {
            guard let v = items[id], let p = v.item?.parent else { continue }
            if groups[p] == nil { parents.append(p) }
            groups[p, default: []].append(v)
        }
        for p in parents {
            guard let kids = groups[p] else { continue }
            let h = host(p)
            let now = h.subviews.compactMap { $0 as? ItemView }.filter { $0.item != nil }
            if now.count == kids.count && zip(now, kids).allSatisfy({ $0 === $1 }) { continue }
            for k in kids where k.superview === h {
                h.bringSubviewToFront(k)
                if let tray = k.tray, tray.superview === h { h.insertSubview(tray, belowSubview: k) }
            }
        }
    }

    func clear(_ stage: Stage) {
        for v in view.subviews.compactMap({ $0 as? ItemView }) { stage.retire(v, fade: false) }
        items.removeAll()
    }
}
