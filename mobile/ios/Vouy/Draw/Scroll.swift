import UIKit

final class Pane: UIView {
    override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        guard !isHidden, isUserInteractionEnabled else { return nil }
        for sub in subviews.reversed() where !sub.isHidden && sub.isUserInteractionEnabled {
            if let hit = sub.hitTest(convert(point, to: sub), with: event) { return hit }
        }
        return nil
    }
}

final class Scroller: UIScrollView {
    override func touchesShouldCancel(in view: UIView) -> Bool {
        true
    }
}

final class ScrollItem: ItemView, UIScrollViewDelegate {
    let scroll = Scroller()
    let pane = Pane()
    var axis: Axis = .down
    var end = false
    var lastTo: Float?
    var sentAt: CGFloat = .nan
    var atTop = true
    var nearEnd = false
    var refresh: UIRefreshControl?
    var fresh = true
    var stuck = false

    override var sort: Sort { .scroll }
    override var host: UIView { pane }
    override var catches: Bool { true }

    override init(frame: CGRect) {
        super.init(frame: frame)
        scroll.addSubview(pane)
        scroll.delegate = self
        scroll.contentInsetAdjustmentBehavior = .never
        scroll.scrollsToTop = false
        scroll.delaysContentTouches = true
        scroll.canCancelContentTouches = true
        scroll.backgroundColor = .clear
        pane.backgroundColor = .clear
    }

    required init?(coder: NSCoder) {
        nil
    }

    var along: CGFloat {
        axis == .across ? scroll.contentOffset.x : scroll.contentOffset.y
    }

    var most: CGFloat {
        axis == .across ? max(scroll.contentSize.width - scroll.bounds.width, 0) : max(scroll.contentSize.height - scroll.bounds.height, 0)
    }

    func isAtEnd() -> Bool {
        along >= most - 24
    }

    func go(_ at: CGFloat, animated: Bool) {
        let v = min(max(at, 0), most)
        let p = axis == .across ? CGPoint(x: v, y: scroll.contentOffset.y) : CGPoint(x: scroll.contentOffset.x, y: v)
        if p != scroll.contentOffset { scroll.setContentOffset(p, animated: animated) }
    }

    override func set(_ n: Item) {
        stuck = item != nil && end && isAtEnd()
        super.set(n)
    }

    override func show(_ kind: Kind, was: Kind?) {
        guard case .scroll(let cw, let ch, let ax, let to, let e, let pages, let bars, let pull, let zoom) = kind else { return }
        if slots[3] !== scroll { slot(3, scroll) }
        if scroll.frame != bounds { scroll.frame = bounds }
        axis = ax
        end = e
        let size = CGSize(width: cg(cw), height: cg(ch))
        if scroll.zoomScale == 1 {
            if pane.frame != CGRect(origin: .zero, size: size) { pane.frame = CGRect(origin: .zero, size: size) }
            if scroll.contentSize != size { scroll.contentSize = size }
        }
        scroll.isPagingEnabled = pages
        scroll.showsVerticalScrollIndicator = bars && ax != .across
        scroll.showsHorizontalScrollIndicator = bars && ax != .down
        scroll.alwaysBounceVertical = ax != .across
        scroll.keyboardDismissMode = ax == .across ? .none : .interactive
        scroll.alwaysBounceHorizontal = ax == .across
        scroll.isDirectionalLockEnabled = ax == .both
        scroll.maximumZoomScale = max(cg(zoom), 1)
        scroll.minimumZoomScale = 1
        scroll.bouncesZoom = zoom > 1
        if pull && refresh == nil {
            let r = UIRefreshControl()
            r.tintColor = (surface?.dark ?? true) ? .white : .darkGray
            r.addTarget(self, action: #selector(pulled), for: .valueChanged)
            scroll.refreshControl = r
            refresh = r
        } else if !pull && refresh != nil {
            scroll.refreshControl = nil
            refresh = nil
        }
        if fresh {
            fresh = false
            go(to.map { cg($0) } ?? (e ? most : 0), animated: false)
            sentAt = along
        } else if let to, to != lastTo {
            go(cg(to), animated: false)
        } else if e && stuck {
            go(most, animated: false)
        }
        lastTo = to
        stuck = false
    }

    func nudge(_ by: Float) {
        let d = cg(by)
        var p = scroll.contentOffset
        if axis == .across { p.x += d } else { p.y += d }
        if !sentAt.isNaN { sentAt += d }
        scroll.contentOffset = p
    }

    @objc func pulled() {
        guard let n = item else { return }
        surface?.did(n.id, .pull)
    }

    func donePulling() {
        refresh?.endRefreshing()
    }

    var hand: Bool { scroll.isTracking || scroll.isDragging || scroll.isDecelerating }

    func report(stopped: Bool) {
        guard let n = item, let s = surface else { return }
        let at = along
        if stopped ? (sentAt.isNaN || abs(at - sentAt) > 0.5) : (sentAt.isNaN || abs(at - sentAt) > 60) {
            sentAt = at
            s.roll(n.id, Float(at), hand: hand || stopped)
        }
    }

    func scrollViewDidScroll(_ scrollView: UIScrollView) {
        guard item != nil, !fresh else { return }
        report(stopped: false)
        guard hand, let n = item, let s = surface else { return }
        let at = along
        if at <= 2 && !atTop {
            atTop = true
            s.did(n.id, .top)
        } else if at > 60 {
            atTop = false
        }
        let span = axis == .across ? scroll.bounds.width : scroll.bounds.height
        if at >= most - span && !nearEnd && most > 0 {
            nearEnd = true
            s.did(n.id, .end)
        } else if at < most - span * 1.5 {
            nearEnd = false
        }
    }

    func scrollViewDidEndDragging(_ scrollView: UIScrollView, willDecelerate decelerate: Bool) {
        if !decelerate { report(stopped: true) }
    }

    func scrollViewDidEndDecelerating(_ scrollView: UIScrollView) {
        report(stopped: true)
    }

    func scrollViewDidEndScrollingAnimation(_ scrollView: UIScrollView) {
        report(stopped: true)
    }

    func scrollViewDidScrollToTop(_ scrollView: UIScrollView) {
        report(stopped: true)
    }

    func viewForZooming(in scrollView: UIScrollView) -> UIView? {
        scroll.maximumZoomScale > 1 ? pane : nil
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        if scroll.frame != bounds { scroll.frame = bounds }
    }

    override func recycle() {
        super.recycle()
        fresh = true
        lastTo = nil
        sentAt = .nan
        atTop = true
        nearEnd = false
        scroll.zoomScale = 1
        scroll.contentOffset = .zero
        refresh?.endRefreshing()
    }
}
