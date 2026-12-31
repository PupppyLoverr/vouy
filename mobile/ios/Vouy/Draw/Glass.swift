import UIKit

final class GlassView: UIView {
    static var liquid = true
    let effect = UIVisualEffectView(effect: nil)
    let wash = UIView()
    var key = ""

    override init(frame: CGRect) {
        super.init(frame: frame)
        isUserInteractionEnabled = false
        effect.frame = bounds
        effect.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        wash.frame = bounds
        wash.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        addSubview(effect)
        addSubview(wash)
    }

    required init?(coder: NSCoder) {
        nil
    }

    func set(tint: Color, blur: Float, rim: Bool, light: Bool, lively: Bool) {
        let plain = UIAccessibility.isReduceTransparencyEnabled
        let k = "\(tint)/\(blur)/\(rim)/\(light)/\(lively)/\(plain)/\(GlassView.liquid)"
        guard k != key else { return }
        key = k
        layer.borderWidth = 0
        if plain {
            effect.effect = nil
            let base: UIColor = light ? UIColor(white: 0.97, alpha: 1) : UIColor(white: 0.11, alpha: 1)
            wash.backgroundColor = alphaOf(tint) > 0 ? uiColor(tint | 0xff).withAlphaComponent(0.92) : base
            wash.isHidden = false
        } else if alphaOf(tint) == 0 && !rim {
            effect.effect = blur > 0 ? UIBlurEffect(style: light ? .light : .dark) : nil
            wash.isHidden = true
        } else if GlassView.liquid && blur > 0 {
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
            effect.effect = blur > 0 ? UIBlurEffect(style: light ? .systemUltraThinMaterialLight : .systemUltraThinMaterialDark) : nil
            wash.backgroundColor = uiColor(tint)
            wash.isHidden = false
            if rim {
                layer.borderWidth = 0.5
                layer.borderColor = light ? UIColor(white: 0, alpha: 0.1).cgColor : UIColor(white: 1, alpha: 0.2).cgColor
            }
        }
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
            layer.addSublayer(r)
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
