import UIKit

final class GlassView: UIView {
    static var liquid = true
    static let full: CGFloat = 20
    let effect = UIVisualEffectView(effect: nil)
    let wash = UIView()
    var key = ""
    var soft: CGFloat = 0
    var softStyle: UIBlurEffect.Style = .dark
    var animator: UIViewPropertyAnimator?

    override init(frame: CGRect) {
        super.init(frame: frame)
        isUserInteractionEnabled = false
        effect.frame = bounds
        effect.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        effect.isUserInteractionEnabled = false
        wash.frame = bounds
        wash.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        wash.isUserInteractionEnabled = false
        addSubview(effect)
        addSubview(wash)
        NotificationCenter.default.addObserver(self, selector: #selector(back), name: UIApplication.willEnterForegroundNotification, object: nil)
    }

    required init?(coder: NSCoder) {
        nil
    }

    func set(tint: Color, blur: Float, rim: Bool, light: Bool, lively: Bool, glass: Bool) {
        let plain = UIAccessibility.isReduceTransparencyEnabled
        let k = "\(tint)/\(blur)/\(rim)/\(light)/\(lively)/\(plain)/\(glass)/\(GlassView.liquid)"
        guard k != key else { return }
        key = k
        layer.borderWidth = 0
        unsoften()
        soft = 0
        effect.effect = nil
        effect.overrideUserInterfaceStyle = light ? .light : .dark
        wash.backgroundColor = alphaOf(tint) > 0 ? uiColor(tint) : nil
        wash.isHidden = alphaOf(tint) == 0
        if plain {
            if glass {
                let base: UIColor = light ? UIColor(white: 0.97, alpha: 1) : UIColor(white: 0.11, alpha: 1)
                wash.backgroundColor = alphaOf(tint) > 0 ? uiColor(tint | 0xff).withAlphaComponent(0.92) : base
                wash.isHidden = false
            }
        } else if glass && GlassView.liquid && blur > 0 && (alphaOf(tint) > 0 || rim) {
            let g = UIGlassEffect(style: .regular)
            g.tintColor = alphaOf(tint) > 0 ? uiColor(tint) : nil
            g.isInteractive = lively
            effect.effect = g
            wash.isHidden = true
            if rim && !light {
                layer.borderWidth = 0.5
                layer.borderColor = UIColor(white: 1, alpha: 0.14).cgColor
            }
        } else {
            soft = cg(blur)
            softStyle = light ? .light : .dark
            soften()
            if glass && rim {
                layer.borderWidth = 0.5
                layer.borderColor = light ? UIColor(white: 0, alpha: 0.1).cgColor : UIColor(white: 1, alpha: 0.2).cgColor
            }
        }
    }

    func soften() {
        guard soft > 0, animator == nil, window != nil else { return }
        effect.effect = nil
        let fx = effect
        let style = softStyle
        let a = UIViewPropertyAnimator(duration: 1, curve: .linear) {
            fx.effect = UIBlurEffect(style: style)
        }
        a.pausesOnCompletion = true
        a.fractionComplete = min(soft / GlassView.full, 1)
        animator = a
        for sub in effect.subviews where sub !== effect.contentView && !String(describing: type(of: sub)).contains("Backdrop") {
            sub.isHidden = true
        }
    }

    func unsoften() {
        guard let a = animator else { return }
        animator = nil
        a.stopAnimation(true)
        effect.effect = nil
    }

    @objc func back() {
        guard animator != nil else { return }
        unsoften()
        soften()
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window == nil { unsoften() } else { soften() }
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        effect.layer.cornerRadius = layer.cornerRadius
        effect.layer.maskedCorners = layer.maskedCorners
        effect.clipsToBounds = layer.cornerRadius > 0
    }
}

final class InsetView: UIView {
    var list: [Shadow] = []
    var corners = Corners(tl: 0, tr: 0, br: 0, bl: 0)
    var rings: [CALayer] = []

    func set(_ shadows: [Shadow], _ c: Corners) {
        list = shadows
        corners = c
        clipsToBounds = true
        rings.forEach { $0.removeFromSuperlayer() }
        rings = shadows.map { s in
            let r = CALayer()
            r.shadowColor = solid(s.color)
            r.shadowOpacity = alphaOf(s.color)
            r.shadowOffset = CGSize(width: cg(s.x), height: cg(s.y))
            r.shadowRadius = cg(s.blur) / 2
            layer.insertSublayer(r, at: 0)
            return r
        }
        setNeedsLayout()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        let box = bounds
        for (r, s) in zip(rings, list) {
            let reach = cg(s.blur) * 2 + abs(cg(s.x)) + abs(cg(s.y)) + abs(cg(s.spread)) + 8
            let ring = UIBezierPath(rect: box.insetBy(dx: -reach, dy: -reach))
            let hole = box.insetBy(dx: cg(s.spread), dy: cg(s.spread))
            if !hole.isNull && !hole.isEmpty {
                ring.append(UIBezierPath(cgPath: roundRect(hole, grown(corners, by: -s.spread))).reversing())
            }
            r.frame = box
            r.shadowPath = ring.cgPath
        }
    }
}
