import CoreText
import UIKit

struct Hold<T>: @unchecked Sendable {
    let value: T
}

func cgColor(_ c: Color) -> CGColor {
    CGColor(
        srgbRed: CGFloat(c >> 24 & 0xff) / 255,
        green: CGFloat(c >> 16 & 0xff) / 255,
        blue: CGFloat(c >> 8 & 0xff) / 255,
        alpha: CGFloat(c & 0xff) / 255
    )
}

func uiColor(_ c: Color) -> UIColor {
    UIColor(cgColor: cgColor(c))
}

func solid(_ c: Color) -> CGColor {
    cgColor(c | 0xff)
}

func alphaOf(_ c: Color) -> Float {
    Float(c & 0xff) / 255
}

func cg(_ v: Float) -> CGFloat {
    CGFloat(v)
}

@MainActor enum Fonts {
    static var kept: [String: UIFont] = [:]

    static func name(_ face: Face) -> String {
        switch face {
        case .regular: "Geist-Regular"
        case .medium: "Geist-Medium"
        case .semiBold: "Geist-SemiBold"
        case .bold: "Geist-Bold"
        case .mono: "GeistMono-Regular"
        case .monoMedium: "GeistMono-Medium"
        }
    }

    static func weight(_ face: Face) -> UIFont.Weight {
        switch face {
        case .regular, .mono: .regular
        case .medium, .monoMedium: .medium
        case .semiBold: .semibold
        case .bold: .bold
        }
    }

    static func mono(_ face: Face) -> Bool {
        face == .mono || face == .monoMedium
    }

    static func font(_ ink: Ink) -> UIFont {
        font(ink.face, cg(ink.size), tabular: ink.tabular, italic: ink.italic)
    }

    static func font(_ face: Face, _ size: CGFloat, tabular: Bool = false, italic: Bool = false) -> UIFont {
        let key = "\(name(face))/\(size)/\(tabular)/\(italic)"
        if let found = kept[key] { return found }
        var f = UIFont(name: name(face), size: size)
            ?? (mono(face) ? UIFont.monospacedSystemFont(ofSize: size, weight: weight(face)) : UIFont.systemFont(ofSize: size, weight: weight(face)))
        if tabular {
            let feature: [UIFontDescriptor.FeatureKey: Int] = [.type: kNumberSpacingType, .selector: kMonospacedNumbersSelector]
            f = UIFont(descriptor: f.fontDescriptor.addingAttributes([.featureSettings: [feature]]), size: size)
        }
        if italic {
            let slant = CGAffineTransform(a: 1, b: 0, c: 0.2, d: 1, tx: 0, ty: 0)
            f = UIFont(descriptor: f.fontDescriptor.withMatrix(slant), size: size)
        }
        kept[key] = f
        return f
    }

    static func register(_ files: [Data]) {
        for data in files {
            guard let provider = CGDataProvider(data: data as CFData), let font = CGFont(provider) else { continue }
            if let name = font.postScriptName as String?, UIFont(name: name, size: 12) != nil { continue }
            CTFontManagerRegisterGraphicsFont(font, nil)
        }
        kept.removeAll()
    }
}

@MainActor enum Shapes {
    static var all: [UInt32: Shape] = [:]
    static var paths: [UInt32: [CGPath]] = [:]

    static func keep(_ list: [Shape]) {
        for s in list {
            all[s.id] = s
            paths[s.id] = nil
        }
    }

    static func paths(_ s: Shape) -> [CGPath] {
        if let found = paths[s.id], all[s.id] == s { return found }
        let made = s.strokes.map { makePath($0.points) }
        if all[s.id] == s { paths[s.id] = made }
        return made
    }
}

func makePath(_ points: [Float]) -> CGPath {
    let path = CGMutablePath()
    var i = 0
    let n = points.count
    func at(_ k: Int) -> CGPoint { CGPoint(x: cg(points[k]), y: cg(points[k + 1])) }
    while i < n {
        switch Int(points[i]) {
        case 0:
            guard i + 2 < n else { return path }
            path.move(to: at(i + 1))
            i += 3
        case 1:
            guard i + 2 < n else { return path }
            if path.isEmpty { path.move(to: at(i + 1)) } else { path.addLine(to: at(i + 1)) }
            i += 3
        case 2:
            guard i + 6 < n else { return path }
            if path.isEmpty { path.move(to: at(i + 1)) }
            path.addCurve(to: at(i + 5), control1: at(i + 1), control2: at(i + 3))
            i += 7
        default:
            if !path.isEmpty { path.closeSubpath() }
            i += 1
        }
    }
    return path
}

func fitted(_ s: Shape, in size: CGSize) -> CGAffineTransform {
    let (vw, vh) = (max(cg(s.w), 0.0001), max(cg(s.h), 0.0001))
    let k = min(size.width / vw, size.height / vh)
    let dx = (size.width - vw * k) / 2 - cg(s.x) * k
    let dy = (size.height - vh * k) / 2 - cg(s.y) * k
    return CGAffineTransform(a: k, b: 0, c: 0, d: k, tx: dx, ty: dy)
}

func radii(_ c: Corners, _ size: CGSize) -> (CGFloat, CGFloat, CGFloat, CGFloat) {
    var (tl, tr, br, bl) = (cg(c.tl), cg(c.tr), cg(c.br), cg(c.bl))
    let w = size.width, h = size.height
    var f: CGFloat = 1
    if tl + tr > 0 { f = min(f, w / (tl + tr)) }
    if bl + br > 0 { f = min(f, w / (bl + br)) }
    if tl + bl > 0 { f = min(f, h / (tl + bl)) }
    if tr + br > 0 { f = min(f, h / (tr + br)) }
    if f < 1 { (tl, tr, br, bl) = (tl * f, tr * f, br * f, bl * f) }
    return (max(tl, 0), max(tr, 0), max(br, 0), max(bl, 0))
}

func roundRect(_ r: CGRect, _ c: Corners) -> CGPath {
    let (tl, tr, br, bl) = radii(c, r.size)
    let p = CGMutablePath()
    p.move(to: CGPoint(x: r.minX + tl, y: r.minY))
    p.addLine(to: CGPoint(x: r.maxX - tr, y: r.minY))
    if tr > 0 { p.addArc(tangent1End: CGPoint(x: r.maxX, y: r.minY), tangent2End: CGPoint(x: r.maxX, y: r.minY + tr), radius: tr) }
    p.addLine(to: CGPoint(x: r.maxX, y: r.maxY - br))
    if br > 0 { p.addArc(tangent1End: CGPoint(x: r.maxX, y: r.maxY), tangent2End: CGPoint(x: r.maxX - br, y: r.maxY), radius: br) }
    p.addLine(to: CGPoint(x: r.minX + bl, y: r.maxY))
    if bl > 0 { p.addArc(tangent1End: CGPoint(x: r.minX, y: r.maxY), tangent2End: CGPoint(x: r.minX, y: r.maxY - bl), radius: bl) }
    p.addLine(to: CGPoint(x: r.minX, y: r.minY + tl))
    if tl > 0 { p.addArc(tangent1End: CGPoint(x: r.minX, y: r.minY), tangent2End: CGPoint(x: r.minX + tl, y: r.minY), radius: tl) }
    p.closeSubpath()
    return p
}

func grown(_ c: Corners, by d: Float) -> Corners {
    Corners(tl: c.tl > 0 ? max(c.tl + d, 0) : 0, tr: c.tr > 0 ? max(c.tr + d, 0) : 0, br: c.br > 0 ? max(c.br + d, 0) : 0, bl: c.bl > 0 ? max(c.bl + d, 0) : 0)
}

func linePoints(_ angle: Float, _ size: CGSize) -> (CGPoint, CGPoint) {
    let w = max(size.width, 1), h = max(size.height, 1)
    let a = CGFloat(angle) * .pi / 180
    let (dx, dy) = (sin(a), -cos(a))
    let half = (abs(w * sin(a)) + abs(h * cos(a))) / 2
    let start = CGPoint(x: (w / 2 - dx * half) / w, y: (h / 2 - dy * half) / h)
    let end = CGPoint(x: (w / 2 + dx * half) / w, y: (h / 2 + dy * half) / h)
    return (start, end)
}

final class GradientView: UIView {
    override class var layerClass: AnyClass { CAGradientLayer.self }
    var grad: CAGradientLayer { layer as! CAGradientLayer }
    var angle: Float = 180
    var radial: (Float, Float, Float, Float)?

    func set(_ fill: Fill) {
        switch fill {
        case .linear(let a, let stops):
            angle = a
            radial = nil
            grad.type = .axial
            put(stops)
        case .radial(let x, let y, let rx, let ry, let stops):
            radial = (x, y, rx, ry)
            grad.type = .radial
            put(stops)
        default:
            break
        }
        place()
    }

    func put(_ stops: [Stop]) {
        grad.colors = stops.map { cgColor($0.color) }
        grad.locations = stops.map { NSNumber(value: min(max($0.at, 0), 1)) }
    }

    func place() {
        let size = bounds.size
        if let (x, y, rx, ry) = radial {
            let w = max(size.width, 1), h = max(size.height, 1)
            grad.startPoint = CGPoint(x: cg(x) / w, y: cg(y) / h)
            grad.endPoint = CGPoint(x: (cg(x) + cg(rx)) / w, y: (cg(y) + cg(ry)) / h)
        } else {
            let (s, e) = linePoints(angle, size)
            grad.startPoint = s
            grad.endPoint = e
        }
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        place()
    }
}

final class PathView: UIView {
    override class var layerClass: AnyClass { CAShapeLayer.self }
    var shape: CAShapeLayer { layer as! CAShapeLayer }
    var make: ((CGRect) -> CGPath)?

    override func layoutSubviews() {
        super.layoutSubviews()
        if let make { shape.path = make(bounds) }
    }
}

func fadeMask(_ fade: Fade, _ size: CGSize) -> CAGradientLayer {
    let g = CAGradientLayer()
    g.frame = CGRect(origin: .zero, size: size)
    g.colors = fade.stops.map { CGColor(gray: 0, alpha: CGFloat(alphaOf($0.color))) }
    g.locations = fade.stops.map { NSNumber(value: min(max($0.at, 0), 1)) }
    let (s, e) = linePoints(fade.angle, size)
    g.startPoint = s
    g.endPoint = e
    return g
}

func plainLook() -> Look {
    Look(
        fill: .none,
        corners: Corners(tl: 0, tr: 0, br: 0, bl: 0),
        edge: nil,
        shadows: [],
        opacity: 1,
        clip: false,
        blur: 0,
        fade: nil,
        turn: 0,
        zoomX: 1,
        zoomY: 1
    )
}

@MainActor enum Motion {
    static func play(_ layer: CALayer, _ move: Move, still: Bool) {
        layer.removeAnimation(forKey: "move")
        guard !still else { return }
        let a: CAAnimation?
        switch move {
        case .none, .blink, .talk:
            a = nil
        case .bob:
            let k = CAKeyframeAnimation(keyPath: "transform.translation.y")
            k.values = [-1.5, 2, -1.5]
            k.keyTimes = [0, 0.5, 1]
            k.duration = 3.96
            a = k
        case .look:
            let k = CAKeyframeAnimation(keyPath: "transform.translation.x")
            k.values = [-2, -2, 2, 2, -2]
            k.keyTimes = [0, 0.4, 0.5, 0.9, 1]
            k.duration = 3.6
            a = k
        case .turn:
            let b = CABasicAnimation(keyPath: "transform.rotation.z")
            b.fromValue = 0
            b.toValue = Double.pi * 2
            b.duration = 1.1
            b.timingFunction = CAMediaTimingFunction(name: .linear)
            a = b
        case .pulse:
            let b = CABasicAnimation(keyPath: "opacity")
            b.fromValue = 1
            b.toValue = 0.45
            b.duration = 0.9
            b.autoreverses = true
            a = b
        case .sway:
            let k = CAKeyframeAnimation(keyPath: "transform.rotation.z")
            k.values = [-0.08, 0.08, -0.08]
            k.keyTimes = [0, 0.5, 1]
            k.duration = 2.4
            a = k
        }
        guard let a else { return }
        if let k = a as? CAKeyframeAnimation, k.timingFunction == nil {
            k.timingFunctions = Array(repeating: CAMediaTimingFunction(name: .easeInEaseOut), count: max((k.values?.count ?? 1) - 1, 1))
        }
        a.repeatCount = .infinity
        a.isRemovedOnCompletion = false
        layer.add(a, forKey: "move")
    }
}
