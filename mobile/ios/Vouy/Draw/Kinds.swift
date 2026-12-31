import CoreText
import UIKit

final class TextCanvas: UIView {
    static let pad: CGFloat = 8
    var runs: [Run] = []
    var chips: [Chip] = []
    var inks: [Ink] = []

    override init(frame: CGRect) {
        super.init(frame: frame)
        isOpaque = false
        backgroundColor = .clear
        contentMode = .topLeft
        isUserInteractionEnabled = false
    }

    required init?(coder: NSCoder) {
        nil
    }

    override func draw(_ rect: CGRect) {
        guard let ctx = UIGraphicsGetCurrentContext() else { return }
        let pad = TextCanvas.pad
        ctx.translateBy(x: pad, y: pad)
        for c in chips {
            ctx.setFillColor(cgColor(c.color))
            ctx.addPath(CGPath(roundedRect: CGRect(x: cg(c.x), y: cg(c.y), width: cg(c.w), height: cg(c.h)), cornerWidth: min(cg(c.radius), cg(c.w) / 2), cornerHeight: min(cg(c.radius), cg(c.h) / 2), transform: nil))
            ctx.fillPath()
        }
        ctx.textMatrix = CGAffineTransform(scaleX: 1, y: -1)
        for r in runs {
            let i = Int(r.ink)
            guard i < inks.count, !r.text.isEmpty else { continue }
            let k = inks[i]
            let font = Fonts.font(k)
            let attrs: [NSAttributedString.Key: Any] = [
                .font: font,
                NSAttributedString.Key(kCTForegroundColorAttributeName as String): cgColor(k.color),
                .kern: NSNumber(value: k.track),
            ]
            let line = CTLineCreateWithAttributedString(NSAttributedString(string: r.text, attributes: attrs))
            ctx.textPosition = CGPoint(x: cg(r.x), y: cg(r.y))
            CTLineDraw(line, ctx)
            if k.under || k.strike {
                let size = cg(k.size)
                let thick = max(size / 15, 1)
                let y = k.under ? cg(r.y) + size * 0.12 : cg(r.y) - size * 0.3
                ctx.setFillColor(cgColor(k.color))
                ctx.fill(CGRect(x: cg(r.x), y: y - thick / 2, width: cg(r.w), height: thick))
            }
        }
    }
}

final class TextItem: ItemView, @preconcurrency UIEditMenuInteractionDelegate {
    let canvas = TextCanvas()
    var words = ""
    var copied = ""
    var menu: UIEditMenuInteraction?
    var pick: UILongPressGestureRecognizer?

    override var sort: Sort { .text }
    override var spoken: String? { words.isEmpty ? nil : words }
    override var catches: Bool { super.catches || pick?.isEnabled == true }

    override func show(_ kind: Kind, was: Kind?) {
        guard case .text(let runs, let chips, let inks, let whole) = kind else { return }
        copied = whole
        let picks = !whole.isEmpty
        if slots[3] !== canvas { slot(3, canvas) }
        let p = TextCanvas.pad
        canvas.autoresizingMask = []
        let frame = bounds.insetBy(dx: -p, dy: -p)
        if canvas.frame != frame { canvas.frame = frame }
        if case .text(let r0, let c0, let i0, _) = was, r0 == runs, c0 == chips, i0 == inks {
            if canvas.frame.size != frame.size { canvas.setNeedsDisplay() }
        } else {
            canvas.runs = runs
            canvas.chips = chips
            canvas.inks = inks
            words = runs.map(\.text).joined(separator: " ")
            canvas.setNeedsDisplay()
        }
        if picks && pick == nil {
            let g = UILongPressGestureRecognizer(target: self, action: #selector(picked(_:)))
            addGestureRecognizer(g)
            pick = g
            let m = UIEditMenuInteraction(delegate: self)
            addInteraction(m)
            menu = m
        }
        pick?.isEnabled = picks
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        let p = TextCanvas.pad
        let frame = bounds.insetBy(dx: -p, dy: -p)
        if canvas.frame.size != frame.size {
            canvas.frame = frame
            canvas.setNeedsDisplay()
        }
    }

    @objc func picked(_ g: UILongPressGestureRecognizer) {
        guard g.state == .began else { return }
        let config = UIEditMenuConfiguration(identifier: nil, sourcePoint: g.location(in: self))
        menu?.presentEditMenu(with: config)
    }

    func editMenuInteraction(_ interaction: UIEditMenuInteraction, menuFor configuration: UIEditMenuConfiguration, suggestedActions: [UIMenuElement]) -> UIMenu? {
        let text = copied
        return UIMenu(children: [UIAction(title: "Copy") { _ in UIPasteboard.general.string = text }])
    }
}

final class StrokesView: UIView {
    var shape: Shape?
    var color: Color = 0xffffffff
    var lines: [CAShapeLayer] = []

    override init(frame: CGRect) {
        super.init(frame: frame)
        isUserInteractionEnabled = false
    }

    required init?(coder: NSCoder) {
        nil
    }

    func set(_ s: Shape?, _ c: Color) {
        let same = s == shape
        shape = s
        color = c
        if !same {
            lines.forEach { $0.removeFromSuperlayer() }
            lines = (s?.strokes ?? []).map { _ in
                let l = CAShapeLayer()
                layer.addSublayer(l)
                return l
            }
        }
        draw()
    }

    func paint(_ p: Paint) -> CGColor? {
        switch p {
        case .none: nil
        case .current: cgColor(color)
        case .fixed(let c): cgColor(c)
        }
    }

    func draw() {
        guard let s = shape else { return }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        let t = fitted(s, in: bounds.size)
        let paths = Shapes.paths(s)
        for (i, l) in lines.enumerated() where i < s.strokes.count && i < paths.count {
            let st = s.strokes[i]
            var tr = t
            l.frame = bounds
            l.path = paths[i].copy(using: &tr)
            l.fillColor = paint(st.fill)
            l.strokeColor = paint(st.line)
            l.lineWidth = cg(st.width) * t.a
            l.lineCap = st.round ? .round : .butt
            l.lineJoin = st.round ? .round : .miter
            l.fillRule = st.evenOdd ? .evenOdd : .nonZero
            l.opacity = st.opacity
            l.lineDashPattern = st.dash.isEmpty ? nil : st.dash.map { NSNumber(value: Double(cg($0) * t.a)) }
        }
        CATransaction.commit()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        draw()
    }
}

final class ShapeItem: ItemView {
    let strokes = StrokesView()
    var motion: Move = .none

    override var sort: Sort { .shape }

    override func show(_ kind: Kind, was: Kind?) {
        if slots[3] !== strokes { slot(3, strokes) }
        switch kind {
        case .shape(let id, let color, let move):
            strokes.set(Shapes.all[id], color)
            if move != motion || was == nil {
                motion = move
                Motion.play(strokes.layer, move, still: still)
            }
        case .drawing(let shape, let color):
            strokes.set(shape, color)
        default:
            break
        }
    }

    override func recycle() {
        super.recycle()
        motion = .none
        strokes.layer.removeAllAnimations()
    }
}

final class DrawingItem: ItemView {
    let strokes = StrokesView()
    override var sort: Sort { .drawing }

    override func show(_ kind: Kind, was: Kind?) {
        if slots[3] !== strokes { slot(3, strokes) }
        if case .drawing(let shape, let color) = kind { strokes.set(shape, color) }
    }
}

enum Svg {
    static func path(_ d: String) -> CGPath {
        let p = CGMutablePath()
        var nums: [CGFloat] = []
        var op: Character = "M"
        var cur = CGPoint.zero
        func flush() {
            switch op {
            case "M":
                var i = 0
                while i + 1 < nums.count {
                    cur = CGPoint(x: nums[i], y: nums[i + 1])
                    if i == 0 { p.move(to: cur) } else { p.addLine(to: cur) }
                    i += 2
                }
            case "L":
                var i = 0
                while i + 1 < nums.count {
                    cur = CGPoint(x: nums[i], y: nums[i + 1])
                    p.addLine(to: cur)
                    i += 2
                }
            case "Q":
                var i = 0
                while i + 3 < nums.count {
                    cur = CGPoint(x: nums[i + 2], y: nums[i + 3])
                    p.addQuadCurve(to: cur, control: CGPoint(x: nums[i], y: nums[i + 1]))
                    i += 4
                }
            case "C":
                var i = 0
                while i + 5 < nums.count {
                    cur = CGPoint(x: nums[i + 4], y: nums[i + 5])
                    p.addCurve(to: cur, control1: CGPoint(x: nums[i], y: nums[i + 1]), control2: CGPoint(x: nums[i + 2], y: nums[i + 3]))
                    i += 6
                }
            case "Z":
                p.closeSubpath()
            default:
                break
            }
            nums.removeAll()
        }
        var token = ""
        func push() {
            if let v = Double(token) { nums.append(CGFloat(v)) }
            token = ""
        }
        for ch in d {
            if "MLQCZ".contains(ch) {
                push()
                flush()
                op = ch
                if ch == "Z" { flush() }
            } else if ch == " " || ch == "," {
                push()
            } else if ch == "-" && !token.isEmpty && token.last != "e" {
                push()
                token = "-"
            } else {
                token.append(ch)
            }
        }
        push()
        flush()
        return p
    }

    static func dots(_ list: [(CGFloat, CGFloat, CGFloat, CGFloat)]) -> CGPath {
        let p = CGMutablePath()
        for (x, y, rx, ry) in list { p.addEllipse(in: CGRect(x: x - rx, y: y - ry, width: rx * 2, height: ry * 2)) }
        return p
    }
}

final class EyesItem: ItemView {
    let face = UIView()
    let eyes = CAShapeLayer()
    let pupils = CAShapeLayer()
    let mouth = CAShapeLayer()
    var mood: Mood?
    var motion: Move = .none

    override var sort: Sort { .eyes }

    override init(frame: CGRect) {
        super.init(frame: frame)
        face.isUserInteractionEnabled = false
        face.layer.addSublayer(eyes)
        face.layer.addSublayer(pupils)
        face.layer.addSublayer(mouth)
    }

    required init?(coder: NSCoder) {
        nil
    }

    static let work = "M2 7Q1 3 7 5L33 11C36 24 4 23 2 7M78 7Q79 3 73 5L47 11C44 24 76 23 78 7"
    static let talk = "M29 20.5Q40 25 51 20.5C52 36 28 36 29 20.5"

    override func show(_ kind: Kind, was: Kind?) {
        guard case .eyes(let m, let color, let move) = kind else { return }
        if slots[3] !== face { slot(3, face) }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        let box = CGRect(x: 0, y: 0, width: 80, height: 32)
        let k = min(bounds.width / box.width, bounds.height / box.height)
        let fit = CGAffineTransform(a: k, b: 0, c: 0, d: k, tx: (bounds.width - box.width * k) / 2, ty: (bounds.height - box.height * k) / 2)
        let c = cgColor(color)
        var eyePath: CGPath
        var mouthPath: CGPath?
        var eyeStroke = false
        var mouthStroke = false
        var pupilPath: CGPath?
        switch m {
        case .work:
            eyePath = Svg.path(EyesItem.work)
            mouthPath = Svg.path("M31 20Q40 28 49 20C49 32 31 32 31 20")
        case .need:
            eyePath = Svg.dots([(19, 14, 13.5, 13.5), (61, 14, 13.5, 13.5)])
            pupilPath = Svg.dots([(22, 12, 4.5, 4.5), (58, 12, 4.5, 4.5)])
            mouthPath = Svg.dots([(40, 26, 4, 3.5)])
        case .done:
            eyePath = Svg.path("M6 15Q18 1 30 15M50 15Q62 1 74 15")
            eyeStroke = true
            mouthPath = Svg.path("M31 19Q40 27 49 19C49 32 31 32 31 19")
        case .fail:
            eyePath = Svg.path("M3 13Q3 10 6 9L31 3C38 20 8 28 3 13M77 13Q77 10 74 9L49 3C42 20 72 28 77 13")
            mouthPath = Svg.path("M33 27Q40 20 47 27")
            mouthStroke = true
        case .idle:
            eyePath = Svg.path("M6 11Q18 19 30 11M50 11Q62 19 74 11")
            eyeStroke = true
        }
        if move == .talk && !mouthStroke && m != .need {
            mouthPath = Svg.path(EyesItem.talk)
        }
        eyePath = moved(eyePath, fit) ?? eyePath
        let mouthFit = moved(mouthPath, fit)
        for (l, path, stroke) in [(eyes, Optional(eyePath), eyeStroke), (mouth, mouthFit, mouthStroke)] {
            l.frame = bounds
            l.path = path
            l.fillColor = stroke ? nil : c
            l.strokeColor = stroke ? c : nil
            l.lineWidth = 5.5 * k
            l.lineCap = .round
            l.lineJoin = .round
        }
        pupils.frame = bounds
        pupils.path = moved(pupilPath, fit)
        pupils.fillColor = cgColor(0x1a1405ff)
        CATransaction.commit()
        if mood != m || motion != move || was == nil {
            mood = m
            motion = move
            animate(eyePath, mouthFit)
        }
    }

    func moved(_ p: CGPath?, _ t: CGAffineTransform) -> CGPath? {
        var t = t
        return p?.copy(using: &t)
    }

    func around(_ p: CGPoint, sx: CGFloat, sy: CGFloat) -> CATransform3D {
        var t = CATransform3DMakeTranslation(p.x, p.y, 0)
        t = CATransform3DScale(t, sx, sy, 1)
        return CATransform3DTranslate(t, -p.x, -p.y, 0)
    }

    func animate(_ eyePath: CGPath, _ mouthPath: CGPath?) {
        for l in [eyes, pupils, mouth, face.layer] { l.removeAllAnimations() }
        guard !still else { return }
        let box = eyePath.boundingBoxOfPath
        let pivot = CGPoint(x: box.midX, y: box.minY + box.height * 0.6)
        if motion != .none {
            let blink = CAKeyframeAnimation(keyPath: "transform")
            blink.values = [CATransform3DIdentity, CATransform3DIdentity, around(pivot, sx: 1, sy: 0.08), CATransform3DIdentity].map { NSValue(caTransform3D: $0) }
            blink.keyTimes = [0, 0.93, 0.965, 1]
            blink.duration = 4.6
            blink.repeatCount = .infinity
            blink.isRemovedOnCompletion = false
            eyes.add(blink, forKey: "blink")
            pupils.add(blink, forKey: "blink")
        }
        switch motion {
        case .talk:
            if let mp = mouthPath {
                let b = mp.boundingBoxOfPath
                let top = CGPoint(x: b.midX, y: b.minY)
                let talk = CAKeyframeAnimation(keyPath: "transform")
                talk.values = [0.42, 1, 0.55, 1.08, 0.36, 0.42].map { NSValue(caTransform3D: around(top, sx: 1, sy: $0)) }
                talk.keyTimes = [0, 0.18, 0.36, 0.58, 0.78, 1]
                talk.timingFunctions = Array(repeating: CAMediaTimingFunction(name: .easeInEaseOut), count: 5)
                talk.duration = 1.3
                talk.repeatCount = .infinity
                talk.isRemovedOnCompletion = false
                mouth.add(talk, forKey: "talk")
            }
        case .look, .bob, .turn, .pulse, .sway:
            Motion.play(face.layer, motion, still: still)
        default:
            break
        }
    }

    override func recycle() {
        super.recycle()
        mood = nil
        motion = .none
        for l in [eyes, pupils, mouth, face.layer] { l.removeAllAnimations() }
    }
}

@MainActor enum Pictures {
    static let cache: NSCache<NSString, CGImageBox> = {
        let c = NSCache<NSString, CGImageBox>()
        c.totalCostLimit = 96 << 20
        return c
    }()
    static var waiting: [String: [(CGImage?) -> Void]] = [:]
    static let session: URLSession = {
        let c = URLSessionConfiguration.default
        c.urlCache = URLCache(memoryCapacity: 16 << 20, diskCapacity: 200 << 20)
        c.requestCachePolicy = .returnCacheDataElseLoad
        return URLSession(configuration: c)
    }()

    static func key(_ src: String, _ px: CGFloat, _ blur: Float) -> String {
        let step: CGFloat = 256
        let b = max(step, (px / step).rounded(.up) * step)
        return "\(src)@\(Int(b))/\(blur)"
    }

    static func cached(_ src: String, px: CGFloat, blur: Float) -> CGImage? {
        cache.object(forKey: key(src, px, blur) as NSString)?.image
    }

    static func url(_ src: String) -> URL? {
        if src.hasPrefix("asset:") {
            let name = String(src.dropFirst(6))
            for ext in ["webp", "png", "jpg", "jpeg"] {
                if let u = Bundle.main.url(forResource: name, withExtension: ext) { return u }
                if let u = Bundle.main.url(forResource: name, withExtension: ext, subdirectory: "pictures") { return u }
            }
            return nil
        }
        if src.hasPrefix("/") { return URL(fileURLWithPath: src) }
        return URL(string: src)
    }

    static func get(_ src: String, px: CGFloat, blur: Float, done: @escaping (CGImage?) -> Void) {
        let k = key(src, px, blur)
        if let hit = cache.object(forKey: k as NSString) {
            done(hit.image)
            return
        }
        if waiting[k] != nil {
            waiting[k]?.append(done)
            return
        }
        waiting[k] = [done]
        let most = max(px, 64)
        let scale: CGFloat = 3
        let target = url(src)
        Task {
            var data: Data?
            if let target {
                if target.isFileURL {
                    data = nil
                } else if target.scheme == "data" {
                    data = try? Data(contentsOf: target)
                } else if let got = try? await session.data(from: target), (got.1 as? HTTPURLResponse).map({ $0.statusCode < 400 }) ?? true {
                    data = got.0
                }
            }
            let file = target?.isFileURL == true ? target : nil
            let got = Hold(value: (data, file))
            let made = await Task.detached(priority: .userInitiated) { () -> Hold<CGImage?> in
                Hold(value: decode(got.value.0, got.value.1, most: most, blur: blur, scale: scale))
            }.value
            if let image = made.value { cache.setObject(CGImageBox(image), forKey: k as NSString, cost: image.bytesPerRow * image.height) }
            let list = waiting.removeValue(forKey: k) ?? []
            for f in list { f(made.value) }
        }
    }

    nonisolated static func decode(_ data: Data?, _ file: URL?, most: CGFloat, blur: Float, scale: CGFloat) -> CGImage? {
        let source: CGImageSource?
        if let file {
            source = CGImageSourceCreateWithURL(file as CFURL, nil)
        } else if let data {
            source = CGImageSourceCreateWithData(data as CFData, nil)
        } else {
            source = nil
        }
        guard let source else { return nil }
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceThumbnailMaxPixelSize: Int(most),
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceShouldCacheImmediately: true,
        ]
        guard let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) else { return nil }
        guard blur > 0 else { return image }
        let ci = CIImage(cgImage: image)
        let soft = ci.clampedToExtent().applyingGaussianBlur(sigma: Double(CGFloat(blur) * scale / 2)).cropped(to: ci.extent)
        return Blur.context.createCGImage(soft, from: ci.extent) ?? image
    }
}

enum Blur {
    static let context = CIContext(options: [.cacheIntermediates: false])
}

final class CGImageBox {
    let image: CGImage
    init(_ image: CGImage) {
        self.image = image
    }
}

final class ImageItem: ItemView {
    let frameView = UIView()
    let pic = CALayer()
    var src = ""
    var size: CGSize = .zero
    var fit: Fit = .cover
    var anchor = CGPoint(x: 0.5, y: 0.5)
    var motion: Move = .none
    var ticket = 0

    override var sort: Sort { .image }

    override init(frame: CGRect) {
        super.init(frame: frame)
        frameView.isUserInteractionEnabled = false
        frameView.clipsToBounds = true
        frameView.layer.addSublayer(pic)
        pic.contentsGravity = .resize
    }

    required init?(coder: NSCoder) {
        nil
    }

    override func show(_ kind: Kind, was: Kind?) {
        guard case .image(let s, let f, let ax, let ay, let blur, let move) = kind else { return }
        if slots[3] !== frameView { slot(3, frameView) }
        frameView.layer.cornerRadius = layer.cornerRadius
        frameView.layer.maskedCorners = layer.maskedCorners
        fit = f
        anchor = CGPoint(x: cg(ax), y: cg(ay))
        if move != motion || was == nil {
            motion = move
            Motion.play(frameView.layer, move, still: still)
        }
        let px = max(bounds.width, bounds.height) * max(traitCollection.displayScale, 1)
        let want = Pictures.key(s, px, blur)
        if want != src || pic.contents == nil {
            let same = src.hasPrefix("\(s)@") && src.hasSuffix("/\(blur)") && pic.contents != nil
            src = want
            ticket += 1
            let mine = ticket
            if let hit = Pictures.cached(s, px: px, blur: blur) {
                put(hit, fade: false)
            } else {
                if !same { pic.contents = nil }
                Pictures.get(s, px: px, blur: blur) { [weak self] image in
                    guard let self, self.ticket == mine, let image else { return }
                    self.put(image, fade: !same)
                }
            }
        } else {
            lay()
        }
    }

    func put(_ image: CGImage, fade: Bool) {
        size = CGSize(width: image.width, height: image.height)
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        pic.contents = image
        lay()
        CATransaction.commit()
        if fade && !still {
            let a = CABasicAnimation(keyPath: "opacity")
            a.fromValue = 0
            a.toValue = 1
            a.duration = 0.18
            pic.add(a, forKey: "in")
        }
    }

    func lay() {
        let w = bounds.width, h = bounds.height
        guard size.width > 0, size.height > 0 else { return }
        var r = CGRect(x: 0, y: 0, width: w, height: h)
        if fit != .fill {
            let k = fit == .cover ? max(w / size.width, h / size.height) : min(w / size.width, h / size.height)
            let (sw, sh) = (size.width * k, size.height * k)
            r = CGRect(x: (w - sw) * anchor.x, y: (h - sh) * anchor.y, width: sw, height: sh)
        }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        pic.frame = r
        CATransaction.commit()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        lay()
    }

    override func recycle() {
        super.recycle()
        ticket += 1
        src = ""
        pic.contents = nil
        motion = .none
        frameView.layer.removeAllAnimations()
    }
}

final class TileItem: ItemView {
    let band = UIView()
    var tiles: [CALayer] = []
    var spec = ""
    var image: CGImage?
    var tw: CGFloat = 390
    var th: CGFloat = 260
    var drift: CGFloat = 0
    var ticket = 0

    override var sort: Sort { .tile }

    override init(frame: CGRect) {
        super.init(frame: frame)
        band.isUserInteractionEnabled = false
        clipsToBounds = true
    }

    required init?(coder: NSCoder) {
        nil
    }

    override func show(_ kind: Kind, was: Kind?) {
        guard case .tile(let src, let w, let h, let d) = kind else { return }
        if slots[3] !== band { slot(3, band) }
        band.autoresizingMask = []
        clipsToBounds = true
        let want = "\(src)/\(w)/\(h)"
        (tw, th, drift) = (max(cg(w), 1), max(cg(h), 1), cg(d))
        if want != spec {
            spec = want
            ticket += 1
            let mine = ticket
            Pictures.get(src, px: max(tw, th) * max(traitCollection.displayScale, 1), blur: 0) { [weak self] img in
                guard let self, self.ticket == mine else { return }
                self.image = img
                self.lay()
            }
        }
        lay()
    }

    func lay() {
        let count = Int((bounds.width / tw).rounded(.up)) + 1
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        while tiles.count < count {
            let t = CALayer()
            t.contentsGravity = .resize
            band.layer.addSublayer(t)
            tiles.append(t)
        }
        while tiles.count > count { tiles.removeLast().removeFromSuperlayer() }
        band.frame = CGRect(x: drift > 0 ? -tw : 0, y: 0, width: CGFloat(count) * tw, height: th)
        for (i, t) in tiles.enumerated() {
            t.frame = CGRect(x: CGFloat(i) * tw, y: 0, width: tw, height: th)
            t.contents = image
        }
        CATransaction.commit()
        if band.layer.animation(forKey: "drift") == nil || band.layer.value(forKey: "driftSpec") as? String != "\(drift)/\(tw)/\(still)" {
            band.layer.removeAnimation(forKey: "drift")
            band.layer.setValue("\(drift)/\(tw)/\(still)", forKey: "driftSpec")
            guard drift != 0, !still else { return }
            let steps = 78
            let a = CAKeyframeAnimation(keyPath: "transform.translation.x")
            let sign: CGFloat = drift > 0 ? 1 : -1
            a.values = (0..<steps).map { Double(CGFloat($0) * tw / CGFloat(steps) * sign) }
            a.keyTimes = (0..<steps).map { NSNumber(value: Double($0) / Double(steps)) }
            a.calculationMode = .discrete
            a.duration = Double(tw / abs(drift))
            a.repeatCount = .infinity
            a.isRemovedOnCompletion = false
            band.layer.add(a, forKey: "drift")
        }
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        lay()
    }

    override func recycle() {
        super.recycle()
        band.layer.removeAllAnimations()
        band.layer.setValue(nil, forKey: "driftSpec")
        spec = ""
        image = nil
        ticket += 1
    }
}

final class ToggleItem: ItemView {
    let track = CALayer()
    let knob = CALayer()
    var on = false
    var colors: (Color, Color) = (0, 0)

    override var sort: Sort { .toggle }
    override var catches: Bool { true }
    override var wantsTaps: Bool { true }

    override init(frame: CGRect) {
        super.init(frame: frame)
        layer.addSublayer(track)
        layer.addSublayer(knob)
        knob.backgroundColor = UIColor.white.cgColor
        knob.shadowColor = UIColor.black.cgColor
        knob.shadowOpacity = 0.12
        knob.shadowRadius = 2
        knob.shadowOffset = CGSize(width: 0, height: 1)
    }

    required init?(coder: NSCoder) {
        nil
    }

    override func show(_ kind: Kind, was: Kind?) {
        guard case .toggle(let o, let color, let off) = kind else { return }
        colors = (color, off)
        let moved = was != nil && on != o
        on = o
        lay(animated: moved)
    }

    func lay(animated: Bool) {
        CATransaction.begin()
        CATransaction.setDisableActions(!animated)
        CATransaction.setAnimationDuration(0.22)
        let h = bounds.height
        track.frame = bounds
        track.cornerRadius = h / 2
        track.backgroundColor = cgColor(on ? colors.0 : colors.1)
        let k = h - 4
        knob.frame = CGRect(x: on ? bounds.width - k - 2 : 2, y: 2, width: k, height: k)
        knob.cornerRadius = k / 2
        CATransaction.commit()
    }

    override func pressed() {
        guard let n = item else { return }
        let want = !on
        surface?.did(n.id, .toggle(on: want))
        if case .toggle(let now, _, _) = item?.kind { on = now }
        lay(animated: true)
        accessibilityValue = on ? "On" : "Off"
    }

    override func speak(_ n: Item) {
        super.speak(n)
        isAccessibilityElement = true
        accessibilityTraits.formUnion([.button, .toggleButton])
        if case .toggle(let o, _, _) = n.kind { accessibilityValue = o ? "On" : "Off" }
    }

    override var accessibilityLabel: String? {
        get {
            if let own = super.accessibilityLabel, !own.isEmpty { return own }
            return rowWords()
        }
        set { super.accessibilityLabel = newValue }
    }

    func rowWords() -> String? {
        var up = superview
        var steps = 0
        while let v = up, !(v is SurfaceView), steps < 3 {
            if let row = v as? ItemView {
                steps += 1
                var words: [String] = []
                row.gather(&words, skipping: self)
                if !words.isEmpty { return words.joined(separator: ", ") }
            }
            up = v.superview
        }
        return nil
    }
}

extension ItemView {
    func gather(_ words: inout [String], skipping: ItemView) {
        for case let kid as ItemView in host.subviews where kid !== skipping && !kid.isHidden {
            if let n = kid.item, !n.label.isEmpty {
                words.append(n.label)
            } else if let said = kid.spoken {
                words.append(said)
            } else {
                kid.gather(&words, skipping: skipping)
            }
        }
    }
}

final class SpinnerItem: ItemView {
    let arc = CAShapeLayer()

    override var sort: Sort { .spinner }

    override init(frame: CGRect) {
        super.init(frame: frame)
        layer.addSublayer(arc)
        arc.fillColor = nil
        arc.lineCap = .round
    }

    required init?(coder: NSCoder) {
        nil
    }

    override func show(_ kind: Kind, was: Kind?) {
        guard case .spinner(let color, let width) = kind else { return }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        arc.frame = bounds
        let k = min(bounds.width, bounds.height) / 18
        let p = UIBezierPath(arcCenter: CGPoint(x: bounds.midX, y: bounds.midY), radius: 7 * k, startAngle: -.pi / 2, endAngle: 0, clockwise: false)
        arc.path = p.cgPath
        arc.strokeColor = cgColor(color)
        arc.lineWidth = cg(width)
        CATransaction.commit()
        if arc.animation(forKey: "spin") == nil || was == nil {
            let a = CABasicAnimation(keyPath: "transform.rotation.z")
            a.fromValue = 0
            a.toValue = Double.pi * 2
            a.duration = still ? 2.4 : 0.8
            a.repeatCount = .infinity
            a.isRemovedOnCompletion = false
            arc.add(a, forKey: "spin")
        }
    }

    override func recycle() {
        super.recycle()
        arc.removeAllAnimations()
    }
}

final class LevelItem: ItemView {
    var bars: [CALayer] = []
    private var look: (color: Color, rest: Color, width: CGFloat) = (0, 0, 3)

    override var sort: Sort { .level }

    override func show(_ kind: Kind, was: Kind?) {
        guard case .level(let color, let rest, let count, let width) = kind else { return }
        let n = Int(count)
        look = (color, rest, cg(width))
        while bars.count < n {
            let b = CALayer()
            layer.addSublayer(b)
            bars.append(b)
        }
        while bars.count > n { bars.removeLast().removeFromSuperlayer() }
        Loud.follow(self)
        place()
    }

    override func place() {
        super.place()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        let n = bars.count
        let step = bounds.width / CGFloat(max(n, 1))
        let h = bounds.height
        let full = Int((CGFloat(n) * 0.77).rounded(.up))
        let heard = Loud.heard.map { Array($0.suffix(full)) }
        for (i, b) in bars.enumerated() {
            let f = CGFloat(i)
            let spoken = i < (heard?.count ?? full)
            var part = abs(sin(f * 0.62) * cos(f * 0.23 + 0.4))
            if let heard { part = spoken ? CGFloat(heard[i]) : 0 }
            let high = 5 + (h - 5) * part
            b.frame = CGRect(x: f * step, y: (h - high) / 2, width: look.width, height: high)
            b.cornerRadius = look.width / 2
            b.backgroundColor = cgColor(spoken ? look.color : look.rest)
        }
        CATransaction.commit()
    }
}
