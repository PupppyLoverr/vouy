import QuartzCore
import ScreenCaptureKit
import AppKit
import ApplicationServices
import AVFoundation
import CoreGraphics
import Foundation

private struct GlideAnnotation {
    let kind: String
    let x: CGFloat
    let y: CGFloat
    let w: CGFloat
    let h: CGFloat
    let text: String
    let expiresAt: TimeInterval
}

private final class GlideAnnotationCanvas: NSView {
    var items: [GlideAnnotation] = []

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        let now = Date().timeIntervalSince1970
        items.removeAll { $0.expiresAt < now }
        if items.isEmpty { return }
        let W = bounds.width
        let H = bounds.height

        for item in items {
            let rx = item.x * W
            let ry = H - (item.y * H)
            let rw = max(24.0, item.w * W)
            let rh = max(24.0, item.h * H)
            let rect = NSRect(x: rx - rw * 0.5, y: ry - rh * 0.5, width: rw, height: rh)

            NSColor.systemBlue.withAlphaComponent(0.14).setFill()
            NSColor.systemBlue.withAlphaComponent(0.92).setStroke()

            if item.kind == "circle" {
                let p = NSBezierPath(ovalIn: rect)
                p.lineWidth = 3.0
                p.fill()
                p.stroke()
            } else {
                let p = NSBezierPath(roundedRect: rect, xRadius: 12.0, yRadius: 12.0)
                p.lineWidth = 3.0
                p.fill()
                p.stroke()
            }

            if !item.text.isEmpty {
                let attrs: [NSAttributedString.Key: Any] = [
                    .font: NSFont.systemFont(ofSize: 13, weight: .semibold),
                    .foregroundColor: NSColor.white,
                ]
                let str = NSAttributedString(string: item.text, attributes: attrs)
                let sz = str.size()
                let pill = NSRect(x: rect.midX - (sz.width + 18) * 0.5, y: rect.maxY + 8, width: sz.width + 18, height: sz.height + 8)
                NSColor.black.withAlphaComponent(0.82).setFill()
                NSBezierPath(roundedRect: pill, xRadius: pill.height * 0.5, yRadius: pill.height * 0.5).fill()
                str.draw(at: NSPoint(x: pill.minX + 9, y: pill.minY + 4))
            }
        }
    }
}

/// The real furry Vouy, as pictures the app sends once.
private enum Furry {
    private static let lock = NSLock()
    private static var clips: [String: (frames: [CGImage], fps: Double)] = [:]

    static func keep(_ name: String, _ frames: [CGImage], _ fps: Double) {
        lock.lock()
        clips[name] = (frames, fps)
        lock.unlock()
        DispatchQueue.main.async { NotificationCenter.default.post(name: .init("vouy.furry"), object: nil) }
    }

    /// Plays a clip on a layer, over and over. Core Animation does it alone.
    static func play(_ name: String, on layer: CALayer) {
        lock.lock()
        let clip = clips[name] ?? clips["idle"]
        lock.unlock()
        layer.removeAnimation(forKey: "furry")
        guard let clip, let first = clip.frames.first else { return }
        layer.contents = first
        guard clip.frames.count > 1, !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion else { return }
        let loop = CAKeyframeAnimation(keyPath: "contents")
        loop.values = clip.frames
        loop.calculationMode = .discrete
        loop.duration = Double(clip.frames.count) / max(1, clip.fps)
        loop.repeatCount = .infinity
        loop.isRemovedOnCompletion = false
        layer.add(loop, forKey: "furry")
    }
}

/// Vouy's own pointer: a plump blue arrow that moves like a hand, in a soft
/// curve, leans into the way it goes and squeezes when it presses. The real
/// furry Vouy flies along behind it and says what it does. Its origin is the tip.
private final class VouyPointer: CALayer {
    private struct Trip {
        let from: CGPoint
        let bend: CGPoint
        let to: CGPoint
        let time: TimeInterval
        let holds: Bool
        var began: TimeInterval = 0
    }

    private static let blue = NSColor(srgbRed: 0.16, green: 0.46, blue: 1, alpha: 1).cgColor
    private let hand = CALayer()
    private let friend = CALayer()
    private let furry = CALayer()
    private let tag = CALayer()
    private let words = CATextLayer()
    private let trail = CAShapeLayer()
    private let still = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
    private var area = CGSize.zero
    private var trips: [Trip] = []
    private var goal = CGPoint.zero
    private var follower = CGPoint.zero
    private var lean: CGFloat = 0
    private var squeeze: CGFloat = 1
    private var tapped: TimeInterval = 0
    private var tapWhenThere = false
    private var holding = false
    private var ink: [(at: CGPoint, time: TimeInterval)] = []
    private var last: TimeInterval = 0
    private var timer: Timer?
    private(set) var text = ""

    init(scale: CGFloat) {
        super.init()
        let quiet: [String: CAAction] = ["position": NSNull(), "bounds": NSNull(), "contents": NSNull(), "hidden": NSNull(), "opacity": NSNull(), "sublayers": NSNull(), "transform": NSNull(), "path": NSNull()]
        let p = CGMutablePath()
        p.move(to: CGPoint(x: 6.5, y: -6.5))
        p.addLine(to: CGPoint(x: 29, y: -14.6))
        p.addLine(to: CGPoint(x: 18.6, y: -18.6))
        p.addLine(to: CGPoint(x: 14.6, y: -29))
        p.closeSubpath()
        func shape(_ width: CGFloat, _ color: CGColor) -> CAShapeLayer {
            let l = CAShapeLayer()
            l.path = p
            l.fillColor = color
            l.strokeColor = color
            l.lineWidth = width
            l.lineJoin = .round
            l.contentsScale = scale
            return l
        }
        // The white edge and the soft shade keep it easy to see on any window.
        let edge = shape(15, NSColor.white.cgColor)
        edge.shadowColor = NSColor.black.cgColor
        edge.shadowOpacity = 0.28
        edge.shadowRadius = 5
        edge.shadowOffset = CGSize(width: 0, height: -2)
        let body = CAGradientLayer()
        body.frame = CGRect(x: 0, y: -36, width: 36, height: 36)
        body.colors = [NSColor(srgbRed: 0.42, green: 0.72, blue: 1, alpha: 1).cgColor, Self.blue, NSColor(srgbRed: 0.1, green: 0.27, blue: 0.86, alpha: 1).cgColor]
        body.locations = [0, 0.45, 1]
        body.startPoint = CGPoint(x: 0, y: 1)
        body.endPoint = CGPoint(x: 0.85, y: 0.1)
        let cut = shape(8.5, NSColor.black.cgColor)
        cut.position = CGPoint(x: 0, y: 36)
        body.mask = cut
        hand.addSublayer(edge)
        hand.addSublayer(body)

        furry.bounds = CGRect(x: 0, y: 0, width: 50, height: 50)
        furry.contentsGravity = .resizeAspect
        furry.minificationFilter = .trilinear
        tag.backgroundColor = NSColor(white: 0.17, alpha: 0.96).cgColor
        tag.cornerRadius = 14
        tag.cornerCurve = .continuous
        words.font = GlideLook.font(12.5, medium: true)
        words.fontSize = 12.5
        words.foregroundColor = NSColor.white.cgColor
        words.truncationMode = .end
        words.contentsScale = scale
        tag.addSublayer(words)
        friend.addSublayer(tag)
        friend.addSublayer(furry)

        trail.fillColor = nil
        trail.strokeColor = Self.blue.copy(alpha: 0.5)
        trail.lineWidth = 6
        trail.lineCap = .round
        trail.lineJoin = .round
        for l in [self, hand, friend, furry, tag, words, trail, edge, body, cut] { l.actions = quiet }
        addSublayer(trail)
        addSublayer(friend)
        addSublayer(hand)
        Furry.play("idle", on: furry)
    }

    override init(layer: Any) { super.init(layer: layer) }
    required init?(coder: NSCoder) { nil }

    func start(at p: CGPoint) {
        position = p
        goal = p
        follower = rest(p)
    }

    func say(_ next: String, in area: CGSize) {
        self.area = area
        if next != text || words.string == nil {
            Furry.play(next.isEmpty ? "idle" : "work", on: furry)
        }
        text = next
        tag.isHidden = next.isEmpty
        guard !next.isEmpty else { return }
        let size = (next as NSString).size(withAttributes: [.font: GlideLook.font(12.5, medium: true)])
        words.string = next
        words.frame = CGRect(x: 0, y: 6, width: min(230, ceil(size.width) + 2), height: 17)
    }

    /// Where the furry one rests: beside the tip, on the side with room.
    private func rest(_ p: CGPoint) -> CGPoint {
        let wide = text.isEmpty ? 70 : 70 + words.frame.width + 40
        return CGPoint(x: p.x + (area.width > 0 && p.x + wide > area.width ? -34 : 48), y: p.y + (p.y < 80 ? 34 : -44))
    }

    /// Goes there in `time`, by way of `via` with the button held.
    func go(to tip: CGPoint, from via: CGPoint?, time: TimeInterval, tap: Bool, hold: Bool?) {
        if let hold { holding = hold }
        tapWhenThere = tap
        trips = []
        goal = tip
        if still {
            position = tip
        } else if time > 0 {
            let first = via ?? tip
            trips.append(trip(position, first, time, false))
            if via != nil { trips.append(trip(first, tip, 0.34, true)) }
        }
        run()
    }

    private func trip(_ a: CGPoint, _ b: CGPoint, _ time: TimeInterval, _ holds: Bool) -> Trip {
        let (dx, dy) = (b.x - a.x, b.y - a.y)
        // A wrist turns, so the way is never quite straight.
        let bow: CGFloat = holds ? 0 : min(0.14, 50 / max(1, hypot(dx, dy))) * (dx < 0 ? -1 : 1)
        return Trip(from: a, bend: CGPoint(x: (a.x + b.x) / 2 - dy * bow, y: (a.y + b.y) / 2 + dx * bow), to: b, time: time, holds: holds)
    }

    private func run() {
        guard timer == nil else { return }
        last = CACurrentMediaTime()
        let t = Timer(timeInterval: 1.0 / 120, repeats: true) { [weak self] _ in self?.step() }
        RunLoop.main.add(t, forMode: .common)
        timer = t
        step()
    }

    func halt() {
        timer?.invalidate()
        timer = nil
    }

    private func step() {
        let now = CACurrentMediaTime()
        let dt = min(0.05, max(0.001, now - last))
        last = now
        let before = position
        var pressed = holding
        if !trips.isEmpty {
            if trips[0].began == 0 { trips[0].began = now }
            let t = trips[0]
            let k = CGFloat(min(1, (now - t.began) / t.time))
            let e = k * k * k * (10 - 15 * k + 6 * k * k)
            let (a, b, c) = ((1 - e) * (1 - e), 2 * (1 - e) * e, e * e)
            position = CGPoint(x: a * t.from.x + b * t.bend.x + c * t.to.x, y: a * t.from.y + b * t.bend.y + c * t.to.y)
            pressed = pressed || t.holds
            if k >= 1 { trips.removeFirst() }
        } else {
            let pull = CGFloat(1 - exp(-dt * 34))
            position = CGPoint(x: before.x + (goal.x - before.x) * pull, y: before.y + (goal.y - before.y) * pull)
        }
        let there = trips.isEmpty && hypot(goal.x - position.x, goal.y - position.y) < 0.6
        if there && tapWhenThere {
            tapWhenThere = false
            tapped = now
            ripple()
        }
        if pressed { ink.append((position, now)) }
        ink.removeAll { now - $0.time > 0.55 }

        let speed = (position.x - before.x) / CGFloat(dt)
        let ease = CGFloat(1 - exp(-dt * 18))
        lean += (max(-0.3, min(0.3, -speed / 5200)) - lean) * ease
        squeeze += ((pressed || now - tapped < 0.09 ? 0.82 : 1) - squeeze) * CGFloat(1 - exp(-dt * 40))
        let seat = rest(position)
        let pull = still ? 1 : CGFloat(1 - exp(-dt * 11))
        follower = CGPoint(x: follower.x + (seat.x - follower.x) * pull, y: follower.y + (seat.y - follower.y) * pull)
        draw()
        if there && !pressed && ink.isEmpty && now - tapped > 0.4 && abs(lean) < 0.004 && hypot(seat.x - follower.x, seat.y - follower.y) < 0.4 { halt() }
    }

    private func draw() {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        hand.transform = CATransform3DRotate(CATransform3DMakeScale(squeeze, squeeze, 1), lean, 0, 0, 1)
        friend.position = CGPoint(x: follower.x - position.x, y: follower.y - position.y)
        furry.transform = CATransform3DMakeRotation(lean * 0.8, 0, 0, 1)
        let w = words.frame.width
        let left = rest(position).x < position.x
        tag.frame = CGRect(x: left ? -w - 32 : 0, y: -17, width: w + 38, height: 28)
        words.frame.origin.x = left ? 13 : 24
        let line = CGMutablePath()
        for (i, dot) in ink.enumerated() {
            let p = CGPoint(x: dot.at.x - position.x, y: dot.at.y - position.y)
            if i == 0 { line.move(to: p) } else { line.addLine(to: p) }
        }
        trail.path = ink.count > 1 ? line : nil
        CATransaction.commit()
    }

    private func ripple() {
        guard !still else { return }
        let ring = CAShapeLayer()
        ring.path = CGPath(ellipseIn: CGRect(x: -26, y: -26, width: 52, height: 52), transform: nil)
        ring.fillColor = Self.blue
        ring.opacity = 0
        insertSublayer(ring, at: 0)
        let grow = CABasicAnimation(keyPath: "transform.scale")
        grow.fromValue = 0.3
        grow.toValue = 1
        let fade = CABasicAnimation(keyPath: "opacity")
        fade.fromValue = 0.5
        fade.toValue = 0
        let both = CAAnimationGroup()
        both.animations = [grow, fade]
        both.duration = 0.29
        both.timingFunction = CAMediaTimingFunction(controlPoints: 0.23, 1, 0.32, 1)
        ring.add(both, forKey: "ripple")
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.35) { ring.removeFromSuperlayer() }
    }
}

private final class GlideAnnotationOverlay {
    static let shared = GlideAnnotationOverlay()
    private var window: NSWindow?
    private var canvas: GlideAnnotationCanvas?
    private var clearTimer: Timer?

    private func ensureWindow() {
        if window != nil { return }
        guard let screen = NSScreen.screens.first else { return }
        let w = NSWindow(contentRect: screen.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        w.isOpaque = false
        w.backgroundColor = .clear
        w.ignoresMouseEvents = true
        w.level = .screenSaver
        w.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary]
        let c = GlideAnnotationCanvas(frame: NSRect(origin: .zero, size: screen.frame.size))
        w.contentView = c
        window = w
        canvas = c
    }

    private var pointer: VouyPointer?

    /// Shows the window over the whole main screen. Main thread only.
    private func raise() -> GlideAnnotationCanvas? {
        ensureWindow()
        guard let win = window, let c = canvas else { return nil }
        if let screen = NSScreen.screens.first {
            win.setFrame(screen.frame, display: false)
            c.frame = NSRect(origin: .zero, size: screen.frame.size)
        }
        c.wantsLayer = true
        win.orderFrontRegardless()
        clearTimer?.invalidate()
        clearTimer = Timer.scheduledTimer(withTimeInterval: 8, repeats: false) { [weak self] _ in self?.lower() }
        return c
    }

    private func lower() {
        clearTimer?.invalidate()
        canvas?.items.removeAll()
        canvas?.needsDisplay = true
        pointer?.halt()
        pointer?.removeFromSuperlayer()
        pointer = nil
        window?.orderOut(nil)
    }

    /// Moves Vouy's pointer. Without a place it stays, or starts at the mouse.
    /// With `via` it goes there first and drags from there.
    func point(to: (CGFloat, CGFloat)?, via: (CGFloat, CGFloat)? = nil, label: String?, click: Bool = false, hold: Bool? = nil, time: TimeInterval = 0) {
        DispatchQueue.main.async {
            guard let c = self.raise(), let root = c.layer, let win = self.window else { return }
            let size = c.bounds.size
            let place = { (p: (CGFloat, CGFloat)) in CGPoint(x: p.0 * size.width, y: (1 - p.1) * size.height) }
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            let p: VouyPointer
            if let old = self.pointer {
                p = old
            } else {
                p = VouyPointer(scale: win.backingScaleFactor)
                let mouse = win.convertPoint(fromScreen: NSEvent.mouseLocation)
                p.start(at: CGPoint(x: min(max(mouse.x, 0), size.width), y: min(max(mouse.y, 0), size.height)))
                p.zPosition = 10
                root.addSublayer(p)
                self.pointer = p
            }
            p.say(label ?? p.text, in: size)
            p.go(to: to.map(place) ?? p.position, from: via.map(place), time: time, tap: click, hold: hold)
            CATransaction.commit()
            if let to { GlideHUDController.shared.letThrough(win.convertPoint(toScreen: place(to))) }
        }
    }

    func add(kind: String, x: CGFloat, y: CGFloat, w: CGFloat, h: CGFloat, text: String) {
        DispatchQueue.main.async {
            guard let c = self.raise() else { return }
            c.items.removeAll { $0.text.isEmpty }
            c.items.append(GlideAnnotation(kind: kind, x: x, y: y, w: w, h: h, text: text, expiresAt: Date().timeIntervalSince1970 + 5))
            c.needsDisplay = true
            DispatchQueue.main.asyncAfter(deadline: .now() + 5.1) { c.needsDisplay = true }
        }
    }

    /// Takes the overlay off the screen while a picture is taken, so the model
    /// never sees it. Returns once it is gone.
    func setCapturing(_ on: Bool) {
        let work = {
            GlideHUDController.shared.fade(on)
            guard let win = self.window else { return }
            win.alphaValue = on ? 0 : 1
            win.displayIfNeeded()
            CATransaction.flush()
        }
        if Thread.isMainThread { return work() }
        let done = DispatchSemaphore(value: 0)
        DispatchQueue.main.async { work(); done.signal() }
        _ = done.wait(timeout: .now() + 0.5)
    }

    func clear() {
        DispatchQueue.main.async { self.lower() }
    }
}

private final class GlideHUDPanel: NSPanel {
    var takesKeys = true
    override var canBecomeKey: Bool { takesKeys }
    override var canBecomeMain: Bool { false }
}

/// Small bars that follow the voice, or breathe while Vouy works.
private final class GlideWave: NSView {
    var press: (() -> Void)?
    var ink = NSColor.white { didSet { state = ""; show(level: 0, on: false, busy: false) } }
    private var bars: [CALayer] = []
    private var state = ""
    /// The voice as it is now, and as the bars show it: up at once, down softly.
    private var voice: CGFloat = 0
    private var shown: CGFloat = 0
    private var clock: Timer?

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        for i in 0..<4 {
            let bar = CALayer()
            bar.cornerRadius = 1.25
            bar.position = CGPoint(x: bounds.midX - 6.75 + CGFloat(i) * 4.5, y: bounds.midY)
            layer?.addSublayer(bar)
            bars.append(bar)
        }
        show(level: 0, on: false, busy: false)
    }

    required init?(coder: NSCoder) { nil }
    deinit { clock?.invalidate() }

    func show(level: Float, on: Bool, busy: Bool) {
        voice = on ? min(1, max(0, CGFloat(level) * 2.6)) : 0
        let next = on ? "on" : busy ? "busy" : "off"
        guard next != state else { return }
        state = next
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        bars.forEach { $0.backgroundColor = ink.withAlphaComponent(on || busy ? 0.95 : 0.5).cgColor }
        CATransaction.commit()
        clock?.invalidate()
        clock = nil
        if next != "off", !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            let t = Timer(timeInterval: 1.0 / 60, repeats: true) { [weak self] _ in self?.move() }
            // Menus and drags must not stop it.
            RunLoop.main.add(t, forMode: .common)
            clock = t
        }
        move()
    }

    /// A slow wave runs through the bars while it listens. A voice makes them
    /// jump, each one in its own way.
    private func move() {
        shown += (voice - shown) * (voice > shown ? 0.45 : 0.12)
        let now = CACurrentMediaTime()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        for (i, bar) in bars.enumerated() {
            let at = Double(i)
            let wave = CGFloat(sin(now * (state == "busy" ? 7 : 3.6) - at * 0.95) + 1) / 2
            let own = CGFloat(abs(sin(now * (9.5 + at * 1.7) + at * 2.1)))
            let part: CGFloat
            switch state {
            case "off": part = [0.3, 0.62, 0.45, 0.25][i]
            case "busy": part = 0.25 + 0.5 * wave
            default: part = clock == nil ? 0.3 + 0.7 * voice : 0.2 + 0.2 * wave * (1 - shown) + shown * (0.3 + 0.5 * own)
            }
            // Height, not scale: the round ends stay round.
            bar.bounds = CGRect(x: 0, y: 0, width: 2.5, height: max(2.5, 16 * min(1, part)))
        }
        CATransaction.commit()
    }

    override func mouseDown(with event: NSEvent) { press?() }
    override func resetCursorRects() { addCursorRect(bounds, cursor: .pointingHand) }
    override func isAccessibilityElement() -> Bool { true }
    override func accessibilityRole() -> NSAccessibility.Role? { .button }
    override func accessibilityPerformPress() -> Bool { press?(); return true }
}

/// Counts from the top, so the panel grows down without moving its rows.
private final class TopDown: NSView {
    override var isFlipped: Bool { true }
}

/// The colors and the fonts of the app, so the panel looks like the chat.
private struct GlideLook {
    private static var names: [String: NSColor] = [:]
    private static var raw: [String: String] = [:]
    private static var sets: [Bool: [String: NSColor]] = [:]
    static var dark = true
    /// What the theme itself is. The glass may need the other one.
    static var theme = true

    /// The colors for a dark or a light glass.
    static func wear(_ next: Bool) {
        dark = next
        names = sets[next] ?? sets[theme] ?? [:]
    }

    /// True when something changed.
    static func take(_ info: [String: Any]?) -> Bool {
        guard let info else { return false }
        let next = info.compactMapValues { $0 as? String }
        guard next != raw else { return false }
        raw = next
        func read(_ all: [String: String]) -> [String: NSColor] {
            all.mapValues { hex in
                let v = UInt32(hex, radix: 16) ?? 0xffffffff
                let n = { (s: UInt32) in CGFloat((v >> s) & 0xff) / 255 }
                return NSColor(srgbRed: n(24), green: n(16), blue: n(8), alpha: n(0))
            }
        }
        let was = sets.isEmpty ? nil : dark
        theme = info["dark"] as? Bool ?? true
        sets = [theme: read(next)]
        if let other = info["other"] as? [String: String] { sets[!theme] = read(other) }
        wear(was ?? theme)
        return true
    }

    static func color(_ name: String) -> NSColor {
        // Cards and bubbles let the glass through, at the strength they have on the page.
        switch name {
        case "bubble": return (names["text"] ?? .white).withAlphaComponent(dark ? 0.13 : 0.09)
        case "card": return (names["text"] ?? .white).withAlphaComponent(dark ? 0.09 : 0.06)
        // Glass is never as plain as a page: hints need a bit more.
        case "faint": return names["muted"] ?? .secondaryLabelColor
        case "code": return (dark ? NSColor.black : NSColor.white).withAlphaComponent(dark ? 0.25 : 0.45)
        default: return names[name] ?? .labelColor
        }
    }

    static func font(_ size: CGFloat, medium: Bool = false) -> NSFont {
        NSFont(name: medium ? "Geist-Medium" : "Geist-Regular", size: size) ?? .systemFont(ofSize: size, weight: medium ? .medium : .regular)
    }

    static func mono(_ size: CGFloat) -> NSFont { NSFont(name: "GeistMono-Regular", size: size) ?? .monospacedSystemFont(ofSize: size, weight: .regular) }

    static func words(_ text: String, _ font: NSFont, _ color: NSColor, line: CGFloat = 0, struck: Bool = false) -> NSAttributedString {
        let how = NSMutableParagraphStyle()
        if line > 0 { (how.minimumLineHeight, how.maximumLineHeight) = (line, line) }
        var all: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: color, .paragraphStyle: how]
        if line > 0 { all[.baselineOffset] = (line - (font.ascender - font.descender)) / 4 }
        if struck { all[.strikethroughStyle] = NSUnderlineStyle.single.rawValue }
        return NSAttributedString(string: text, attributes: all)
    }
}

/// The living Vouy at the left of the panel.
private final class GlideFace: NSView {
    private var clip = ""

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer?.contentsGravity = .resizeAspect
        layer?.minificationFilter = .trilinear
        NotificationCenter.default.addObserver(forName: .init("vouy.furry"), object: nil, queue: .main) { [weak self] _ in
            guard let self, let layer = self.layer, !self.clip.isEmpty else { return }
            Furry.play(self.clip, on: layer)
        }
    }

    required init?(coder: NSCoder) { nil }

    func play(_ next: String) {
        guard next != clip, let layer else { return }
        clip = next
        Furry.play(next, on: layer)
    }
}

/// One answer of a question, as in the chat: its number, words, and a quiet
/// detail at the right.
private final class GlideChoice: NSView {
    var press: (() -> Void)?
    var lit = false { didSet { paint() } }
    private var over = false

    init(frame: NSRect, number: Int, text: String, detail: String) {
        super.init(frame: frame)
        wantsLayer = true
        layer?.cornerRadius = 9
        layer?.cornerCurve = .continuous
        func line(_ words: String, _ font: NSFont, _ color: String) -> NSTextField {
            let t = NSTextField(labelWithString: words)
            t.font = font
            t.textColor = GlideLook.color(color)
            addSubview(t)
            return t
        }
        let chip = NSView(frame: NSRect(x: 10, y: (frame.height - 20) / 2, width: 20, height: 20))
        chip.wantsLayer = true
        chip.layer?.backgroundColor = GlideLook.color("hover").cgColor
        chip.layer?.cornerRadius = 6
        addSubview(chip)
        let count = line(String(number), GlideLook.font(12), "muted")
        count.alignment = .center
        count.frame = NSRect(x: 10, y: (frame.height - 16) / 2, width: 20, height: 16)
        let room = frame.width - 50
        let name = line(text, GlideLook.font(13.5), "text")
        name.lineBreakMode = .byTruncatingTail
        let nw = min(ceil((text as NSString).size(withAttributes: [.font: GlideLook.font(13.5)]).width) + 8, detail.isEmpty ? room : room * 0.6)
        name.frame = NSRect(x: 40, y: (frame.height - 18) / 2, width: nw, height: 18)
        if !detail.isEmpty {
            let side = line(detail, GlideLook.font(12), "muted")
            side.alignment = .right
            side.lineBreakMode = .byTruncatingMiddle
            side.frame = NSRect(x: 40 + nw + 8, y: (frame.height - 16) / 2, width: room - nw - 8, height: 16)
        }
        toolTip = detail.isEmpty ? nil : detail
        setAccessibilityLabel(detail.isEmpty ? text : text + ", " + detail)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self))
    }

    required init?(coder: NSCoder) { nil }

    private func paint() { layer?.backgroundColor = over || lit ? GlideLook.color("hover").cgColor : nil }
    override func mouseEntered(with event: NSEvent) { over = true; paint() }
    override func mouseExited(with event: NSEvent) { over = false; paint() }
    override var mouseDownCanMoveWindow: Bool { false }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func mouseDown(with event: NSEvent) {}
    override func mouseUp(with event: NSEvent) { if bounds.contains(convert(event.locationInWindow, from: nil)) { press?() } }
    override func resetCursorRects() { addCursorRect(bounds, cursor: .pointingHand) }
    override func isAccessibilityElement() -> Bool { true }
    override func accessibilityRole() -> NSAccessibility.Role? { .button }
    override func accessibilityPerformPress() -> Bool { press?(); return true }
}

/// What it is doing: the parts of the task, the last steps, and work beside it.
private struct GlideWork: Equatable {
    struct Part: Equatable { let text: String; let done: Bool }
    var steps: [[String]] = []
    var plan: [Part] = []
    var choices: [[String]] = []
    var jobs = 0
    var count = 0
}

private struct GlideTurn: Equatable {
    let user: Bool
    let text: String
}

/// The small dark glass panel at the top of the screen. It is one row until
/// there is something to read, then a compact chat opens below the row.
private final class GlideHUDController: NSObject, NSTextFieldDelegate {
    static let shared = GlideHUDController()
    private static let width: CGFloat = 396
    private static let bar: CGFloat = 46
    private static let most: CGFloat = 400
    private let lock = NSLock()
    private var events: [String] = []
    private var isOpen = false
    /// Tells the app at once that an event waits.
    var wake: (@convention(c) () -> Void)?
    private var panel: GlideHUDPanel?
    private var field: NSTextField?
    private var wave: GlideWave?
    private var more: NSButton?
    private var main: NSButton?
    private var chat: NSScrollView?
    private var page: TopDown?
    private var go: NSButton?
    private var labels = [String: String]()
    private var models = [String]()
    private var selectedModel = ""
    private var dictating = false
    private var flags: Int32 = 0
    private var shownIcon = ""
    private var lastTranscript = ""
    private var turns: [GlideTurn] = []
    private var question = ""
    private var action = ""
    private var work = GlideWork()
    private var face: GlideFace?
    private var nope: NSButton?
    private var icons = [String: NSImage]()
    private var rows: [GlideChoice] = []
    private var lit = -1
    private var began = 0
    private var glad: TimeInterval = 0
    private var through: DispatchWorkItem?
    private var thinking = false
    private var tall: CGFloat = 0
    private var folded = false
    private var escMonitors: [Any] = []
    private var lastEsc: TimeInterval = 0

    private var busy: Bool { flags & 2 != 0 || flags & 4 != 0 }
    private var asking: Bool { flags & 32 != 0 }
    private var typed: String { field?.stringValue.trimmingCharacters(in: .whitespacesAndNewlines) ?? "" }

    private func label(_ key: String) -> String { labels[key] ?? key }

    private func pushEvent(_ dict: [String: Any]) {
        guard let data = try? JSONSerialization.data(withJSONObject: dict), let s = String(data: data, encoding: .utf8) else { return }
        lock.lock()
        events.append(s)
        let tell = wake
        lock.unlock()
        tell?()
    }

    func popEvent() -> String? {
        lock.lock()
        defer { lock.unlock() }
        return events.isEmpty ? nil : events.removeFirst()
    }

    func setWake(_ call: (@convention(c) () -> Void)?) {
        lock.lock()
        wake = call
        lock.unlock()
    }

    func openState() -> Bool {
        lock.lock()
        defer { lock.unlock() }
        return isOpen
    }

    private func setOpen(_ on: Bool) {
        lock.lock()
        isOpen = on
        lock.unlock()
    }

    func fade(_ away: Bool) { panel?.alphaValue = away ? 0 : 1 }

    /// A click on something behind the panel goes through it.
    func letThrough(_ spot: NSPoint) {
        guard let panel, panel.isVisible, panel.frame.insetBy(dx: -6, dy: -6).contains(spot) else { return }
        through?.cancel()
        panel.ignoresMouseEvents = true
        panel.alphaValue = 0.35
        let back = DispatchWorkItem { [weak self] in
            self?.panel?.ignoresMouseEvents = false
            self?.panel?.alphaValue = 1
        }
        through = back
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.9, execute: back)
    }

    /// Gives the keyboard back to the app behind, so typed text lands there.
    func releaseKeys() {
        guard let panel, panel.isKeyWindow else { return }
        panel.makeFirstResponder(nil)
        panel.takesKeys = false
        panel.orderOut(nil)
        panel.orderFrontRegardless()
        panel.takesKeys = true
    }

    // MARK: menu

    @objc private func toggleDictation() {
        dictating.toggle()
        field?.isEditable = !dictating
        if dictating { panel?.makeFirstResponder(nil) } else { field?.stringValue = "" }
        pushEvent(["type": "dictation", "enabled": dictating])
    }

    @objc private func copyText() {
        let text = dictating ? typed : turns.last { !$0.user }?.text ?? typed
        guard !text.isEmpty else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
    }

    @objc private func newChat() { pushEvent(["type": "new_chat"]) }

    @objc private func toggleFold() {
        folded.toggle()
        layout(animated: true)
    }

    @objc private func chooseModel(_ sender: NSMenuItem) {
        selectedModel = sender.title
        pushEvent(["type": "model", "model": selectedModel])
    }

    @objc private func toggleThinking() {
        thinking.toggle()
        pushEvent(["type": "toggle_mode"])
    }

    @objc private func closeAll() {
        if busy { pushEvent(["type": "stop"]) }
        hide()
        pushEvent(["type": "close"])
    }

    @objc private func showMenu() {
        guard let button = more else { return }
        let menu = NSMenu()
        menu.autoenablesItems = false
        func item(_ name: String, _ symbol: String, _ action: Selector?) -> NSMenuItem {
            let entry = NSMenuItem(title: label(name), action: action, keyEquivalent: "")
            entry.target = self
            entry.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)
            menu.addItem(entry)
            return entry
        }
        if !turns.isEmpty {
            _ = item("New chat", "square.and.pencil", #selector(newChat))
            _ = item(folded ? "Show chat" : "Hide chat", folded ? "chevron.down" : "chevron.up", #selector(toggleFold))
            _ = item("Copy", "doc.on.doc", #selector(copyText))
            menu.addItem(.separator())
        }
        let model = item("Model", "slider.horizontal.3", nil)
        let choices = NSMenu()
        for name in models {
            let option = NSMenuItem(title: name, action: #selector(chooseModel(_:)), keyEquivalent: "")
            option.target = self
            option.state = name == selectedModel ? .on : .off
            choices.addItem(option)
        }
        model.submenu = choices
        item("Thinking", "hourglass", #selector(toggleThinking)).state = thinking ? .on : .off
        item("Dictation", "text.cursor", #selector(toggleDictation)).state = dictating ? .on : .off
        menu.addItem(.separator())
        _ = item("Close", "xmark", #selector(closeAll))
        menu.popUp(positioning: nil, at: NSPoint(x: 0, y: button.bounds.maxY + 6), in: button)
    }

    // MARK: building

    /// Real liquid glass where the system has it, a strong blur before that.
    /// `paint` tints it with the page color of the theme, so text stays clear.
    private func surface(_ inside: NSView) -> NSView {
        func shape(_ view: NSView) {
            view.wantsLayer = true
            view.layer?.cornerRadius = Self.bar / 2
            view.layer?.cornerCurve = .continuous
            view.layer?.masksToBounds = true
        }
        #if compiler(>=6.2)
        if #available(macOS 26.0, *), !NSWorkspace.shared.accessibilityDisplayShouldReduceTransparency {
            let glass = NSGlassEffectView(frame: inside.frame)
            glass.cornerRadius = Self.bar / 2
            shape(glass)
            shape(inside)
            glass.contentView = inside
            // The glass does the work. This thin layer is only as strong as
            // the text needs over what is behind it right now.
            tint = { [weak inside] color, much in inside?.layer?.backgroundColor = color.withAlphaComponent(much).cgColor }
            return glass
        }
        #endif
        let blur = NSVisualEffectView(frame: inside.frame)
        blur.material = .hudWindow
        blur.blendingMode = .behindWindow
        blur.state = .active
        shape(blur)
        let shade = NSView(frame: blur.bounds)
        shade.wantsLayer = true
        shade.autoresizingMask = [.width, .height]
        blur.addSubview(shade)
        inside.autoresizingMask = [.width, .height]
        blur.addSubview(inside)
        tint = { [weak shade] color, much in shade?.layer?.backgroundColor = color.withAlphaComponent(max(much, 0.45)).cgColor }
        return blur
    }

    private var tint: ((NSColor, CGFloat) -> Void)?
    /// How strong the page color is over the glass. This much without a look
    /// at the screen, for example before the person allowed it.
    private var veil: CGFloat = 0.55
    private var sense: Timer?
    private var sensing = false

    /// Looks at what is behind the panel, a few pixels only, and wears dark or
    /// light glass to match, so it stays clear and the text stays readable.
    private func feel() {
        guard #available(macOS 26.0, *), let panel, panel.isVisible, !sensing, CGPreflightScreenCaptureAccess(),
              let screen = panel.screen, let id = screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? CGDirectDisplayID else { return }
        sensing = true
        let mine = CGWindowID(panel.windowNumber)
        let at = CGRect(x: panel.frame.minX - screen.frame.minX, y: screen.frame.maxY - panel.frame.maxY, width: panel.frame.width, height: panel.frame.height)
        Task { [weak self] in
            let seen = await Self.behind(at, display: id, but: mine)
            await MainActor.run {
                self?.sensing = false
                if let seen { self?.match(seen) }
            }
        }
    }

    /// How bright it is there, in parts from 0 to 1, darkest first.
    @available(macOS 26.0, *)
    private static func behind(_ at: CGRect, display: CGDirectDisplayID, but window: CGWindowID) async -> [CGFloat]? {
        guard let all = try? await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true),
              let shown = all.displays.first(where: { $0.displayID == display }) else { return nil }
        let how = SCStreamConfiguration()
        let side = 20
        how.sourceRect = at
        (how.width, how.height) = (side, side)
        how.scalesToFit = true
        how.preservesAspectRatio = false
        how.showsCursor = false
        let filter = SCContentFilter(display: shown, excludingWindows: all.windows.filter { $0.windowID == window })
        guard let shot = try? await SCScreenshotManager.captureImage(contentFilter: filter, configuration: how) else { return nil }
        var grey = [UInt8](repeating: 0, count: side * side)
        let drawn = grey.withUnsafeMutableBytes { to -> Bool in
            guard let c = CGContext(data: to.baseAddress, width: side, height: side, bitsPerComponent: 8, bytesPerRow: side, space: CGColorSpaceCreateDeviceGray(), bitmapInfo: 0) else { return false }
            c.draw(shot, in: CGRect(x: 0, y: 0, width: side, height: side))
            return true
        }
        return drawn ? grey.sorted().map { CGFloat($0) / 255 } : nil
    }

    private func match(_ seen: [CGFloat]) {
        let mean = seen.reduce(0, +) / CGFloat(seen.count)
        // Near the middle it keeps what it has, so it never flickers.
        let dark = mean < 0.42 ? true : mean > 0.58 ? false : GlideLook.dark
        // The glass itself already pulls what is behind it this far. The veil
        // does the rest for the part that is hardest to read on.
        let hard = seen[dark ? seen.count * 9 / 10 : seen.count / 10]
        let through = dark ? 0.18 + 0.44 * hard : 0.45 + 0.5 * hard
        let need = dark ? 1 - 0.27 / through : (0.8 - through) / (1 - through)
        let next = min(max(need, 0.08), 0.7)
        let turned = dark != GlideLook.dark
        guard turned || abs(next - veil) > 0.04 else { return }
        veil = next
        if !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion, let layer = panel?.contentView?.layer {
            let soft = CATransition()
            soft.duration = 0.22
            layer.add(soft, forKey: "match")
        }
        guard turned else { return tint?(GlideLook.color("canvas"), veil) ?? () }
        GlideLook.wear(dark)
        paint()
        if let field, let hint = field.placeholderAttributedString?.string {
            field.placeholderAttributedString = NSAttributedString(string: hint, attributes: [.font: GlideLook.font(14), .foregroundColor: GlideLook.color("muted")])
        }
        fill()
        layout(animated: false)
    }

    /// Gives everything that stays the colors of the theme.
    private func paint() {
        panel?.appearance = NSAppearance(named: GlideLook.dark ? .darkAqua : .aqua)
        tint?(GlideLook.color("canvas"), veil)
        field?.textColor = GlideLook.color("text")
        more?.contentTintColor = GlideLook.color("soft")
        go?.layer?.backgroundColor = GlideLook.color("accent").cgColor
        nope?.layer?.backgroundColor = GlideLook.color("hover").cgColor
        wave?.ink = GlideLook.color("text")
        shownIcon = ""
        setIcon()
    }

    private func round(_ button: NSButton, _ color: NSColor) {
        button.title = ""
        button.isBordered = false
        button.wantsLayer = true
        button.layer?.backgroundColor = color.cgColor
        button.layer?.cornerRadius = button.frame.height / 2
    }

    private func build() {
        if panel != nil { return }
        let w = Self.width, h = Self.bar
        let area = NSScreen.main?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1440, height: 900)
        let p = GlideHUDPanel(contentRect: NSRect(x: area.midX - w / 2, y: area.maxY - h - 10, width: w, height: h), styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        p.isOpaque = false
        p.backgroundColor = .clear
        p.hasShadow = true
        p.level = .statusBar
        p.becomesKeyOnlyIfNeeded = true
        p.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary]
        p.isMovableByWindowBackground = true

        let inside = TopDown(frame: NSRect(x: 0, y: 0, width: w, height: h))

        let face = GlideFace(frame: NSRect(x: 5, y: 2, width: 42, height: 42))
        inside.addSubview(face)
        self.face = face

        let wave = GlideWave(frame: NSRect(x: w - 104, y: 8, width: 30, height: 30))
        wave.press = { [weak self] in self?.pushEvent(["type": "toggle_voice"]) }
        inside.addSubview(wave)

        let field = NSTextField(frame: NSRect(x: 52, y: 13.5, width: w - 52 - 108, height: 19))
        field.isBordered = false
        field.drawsBackground = false
        field.focusRingType = .none
        field.font = GlideLook.font(14)
        field.cell?.isScrollable = true
        field.cell?.lineBreakMode = .byTruncatingTail
        field.delegate = self
        field.target = self
        field.action = #selector(submit)
        field.wantsLayer = true
        inside.addSubview(field)

        let more = NSButton(frame: NSRect(x: w - 72, y: 9, width: 28, height: 28))
        round(more, .clear)
        more.imagePosition = .imageOnly
        more.image = NSImage(systemSymbolName: "ellipsis", accessibilityDescription: nil)
        more.symbolConfiguration = .init(pointSize: 13, weight: .semibold)
        more.target = self
        more.action = #selector(showMenu)
        inside.addSubview(more)

        let main = NSButton(frame: NSRect(x: w - 38, y: 8, width: 30, height: 30))
        round(main, .white)
        main.imagePosition = .imageOnly
        main.contentTintColor = .black
        main.target = self
        main.action = #selector(pressMain)
        inside.addSubview(main)

        let chat = NSScrollView(frame: NSRect(x: 0, y: h, width: w, height: 0))
        chat.drawsBackground = false
        chat.hasVerticalScroller = false
        chat.autohidesScrollers = true
        chat.scrollerStyle = .overlay
        chat.automaticallyAdjustsContentInsets = false
        let page = TopDown(frame: NSRect(x: 0, y: 0, width: w, height: 0))
        chat.documentView = page
        inside.addSubview(chat)

        let go = NSButton(frame: NSRect(x: 0, y: 0, width: 90, height: 30))
        round(go, .white)
        go.target = self
        go.action = #selector(allow)
        go.isHidden = true

        let nope = NSButton(frame: NSRect(x: 0, y: 0, width: 90, height: 30))
        round(nope, NSColor.white.withAlphaComponent(0.14))
        nope.target = self
        nope.action = #selector(deny)
        nope.isHidden = true
        self.nope = nope

        p.contentView = surface(inside)
        (panel, self.field, self.more, self.wave, self.main, self.chat, self.page, self.go) = (p, field, more, wave, main, chat, page, go)
    }

    /// Draws the turns. What was said last is in view.
    private func fill() {
        guard let page, let chat else { return }
        page.subviews.forEach { $0.removeFromSuperview() }
        let w = Self.width
        var y: CGFloat = 2
        rows = []
        let working = busy || !work.steps.isEmpty
        // While it works only the last words count, so the steps have room.
        for turn in turns.suffix(working ? 1 : 30) {
            y = write(turn, y, page)
        }
        if working { y = tell(y, page) }
        if !question.isEmpty { y = ask(y, page) }
        lit = -1
        tall = y + 4
        page.frame = NSRect(x: 0, y: 0, width: w, height: tall)
        chat.contentView.scroll(to: NSPoint(x: 0, y: max(0, tall - min(tall, Self.most))))
        chat.reflectScrolledClipView(chat.contentView)
    }

    @discardableResult private func line(_ words: NSAttributedString, _ frame: NSRect, _ page: NSView) -> NSTextField {
        let t = NSTextField(labelWithAttributedString: words)
        t.lineBreakMode = .byTruncatingTail
        t.frame = frame
        page.addSubview(t)
        return t
    }

    private func picture(_ name: String, _ color: String, _ frame: NSRect, _ page: NSView) {
        let view = NSImageView(frame: frame)
        view.image = icons[name]
        view.imageScaling = .scaleProportionallyUpOrDown
        view.contentTintColor = GlideLook.color(color)
        page.addSubview(view)
    }

    private func box(_ frame: NSRect, _ color: String, _ radius: CGFloat, _ page: NSView) -> TopDown {
        let view = TopDown(frame: frame)
        view.wantsLayer = true
        view.layer?.backgroundColor = GlideLook.color(color).cgColor
        view.layer?.cornerRadius = radius
        view.layer?.cornerCurve = .continuous
        page.addSubview(view)
        return view
    }

    /// One line of the rail, as in the chat: icon, quiet verb, clear name.
    private func step(_ icon: String, _ verb: String, _ name: String, _ detail: String, _ y: CGFloat, _ page: NSView) {
        picture(icon, "soft", NSRect(x: 18, y: y + 5, width: 16, height: 16), page)
        let words = NSMutableAttributedString(attributedString: GlideLook.words(verb, GlideLook.font(13.5), GlideLook.color(name.isEmpty && detail.isEmpty ? "soft" : "muted")))
        if !name.isEmpty { words.append(GlideLook.words((verb.isEmpty ? "" : "  ") + name, GlideLook.font(13.5, medium: true), GlideLook.color("text"))) }
        if !detail.isEmpty { words.append(GlideLook.words("  " + detail, GlideLook.font(12), GlideLook.color("faint"))) }
        line(words, NSRect(x: 45, y: y + 4, width: Self.width - 63, height: 18), page)
    }

    private func rail(_ from: CGFloat, _ to: CGFloat, _ page: NSView) {
        _ = box(NSRect(x: 25.5, y: from, width: 1, height: max(0, to - from)), "line", 0, page)
    }

    /// The todo list and the last steps, drawn like the ones in the chat.
    private func tell(_ top: CGFloat, _ page: NSView) -> CGFloat {
        var y = top
        let w = Self.width
        if !work.plan.isEmpty {
            let done = work.plan.filter(\.done).count
            step("plan", label("Plan"), "", label("{done} of {total}").replacingOccurrences(of: "{done}", with: String(done)).replacingOccurrences(of: "{total}", with: String(work.plan.count)), y, page)
            let start = y
            y += 30
            let now = work.plan.firstIndex { !$0.done } ?? work.plan.count
            let from = max(0, min(now - 2, work.plan.count - 6))
            let shown = Array(work.plan.enumerated())[from..<min(work.plan.count, from + 6)]
            let list = box(NSRect(x: 45, y: y, width: w - 59, height: CGFloat(shown.count) * 26 + 18), "card", 14, page)
            var at: CGFloat = 9
            for (i, part) in shown {
                let live = i == now
                picture(live ? "now" : "todo", live ? "text" : "faint", NSRect(x: 13, y: at + 5.5, width: 15, height: 15), list)
                line(GlideLook.words(part.text, GlideLook.font(13, medium: live), GlideLook.color(part.done ? "muted" : live ? "text" : "soft"), struck: part.done), NSRect(x: 38, y: at + 4.5, width: list.frame.width - 50, height: 17), list)
                at += 26
            }
            y += list.frame.height + 12
            if !work.steps.isEmpty { rail(start + 26, y, page) }
        }
        for (i, s) in work.steps.enumerated() where s.count > 2 {
            step(icons[s[0]] == nil ? "click" : s[0], s[1], s[2], "", y, page)
            if i < work.steps.count - 1 { rail(y + 26, y + 32, page) }
            y += 32
        }
        if work.jobs > 0 {
            _ = line(GlideLook.words(label("{n} in the background").replacingOccurrences(of: "{n}", with: String(work.jobs)), GlideLook.font(12), GlideLook.color("faint")), NSRect(x: 45, y: y - 2, width: w - 63, height: 16), page)
            y += 22
        }
        return y
    }

    /// A question with answers, or a permission. Both are the cards of the chat.
    private func ask(_ top: CGFloat, _ page: NSView) -> CGFloat {
        let w = Self.width - 28
        let allow = asking && work.choices.isEmpty && !action.isEmpty
        let card = box(NSRect(x: 14, y: top + 4, width: w, height: 0), "card", 18, page)
        var y: CGFloat = 14
        func text(_ words: NSAttributedString, _ x: CGFloat, _ room: CGFloat, _ into: NSView, _ at: CGFloat) -> CGFloat {
            let t = NSTextField(wrappingLabelWithString: "")
            t.attributedStringValue = words
            t.isSelectable = false
            let size = t.cell?.cellSize(forBounds: NSRect(x: 0, y: 0, width: room, height: 4000)) ?? .zero
            t.frame = NSRect(x: x, y: at, width: room, height: ceil(size.height))
            into.addSubview(t)
            return ceil(size.height)
        }
        if allow {
            picture("click", "soft", NSRect(x: 14, y: y + 1.5, width: 16, height: 16), card)
            y += text(GlideLook.words(label("Allow Vouy to use this tool?"), GlideLook.font(14, medium: true), GlideLook.color("text")), 38, w - 52, card, y) + 12
            let what = box(NSRect(x: 14, y: y, width: w - 28, height: 0), "code", 10, card)
            let h = text(GlideLook.words(question, GlideLook.mono(12), GlideLook.color("text"), line: 19), 10, w - 48, what, 9)
            what.frame.size.height = h + 18
            y += h + 18 + 12
        } else {
            y += text(GlideLook.words(question, GlideLook.font(14), GlideLook.color("text"), line: 21), 16, w - 32, card, y) + (rows.isEmpty && work.choices.isEmpty ? 0 : 6)
        }
        for (i, choice) in work.choices.enumerated() {
            let row = GlideChoice(frame: NSRect(x: 8, y: y, width: w - 16, height: 34), number: i + 1, text: choice[0], detail: choice.count > 1 ? choice[1] : "")
            row.press = { [weak self] in self?.pick(i) }
            card.addSubview(row)
            rows.append(row)
            y += 36
        }
        if !work.choices.isEmpty { y -= 8 }
        // The buttons of the chat: the first is the main one, both at the left.
        if let go, let nope, !action.isEmpty {
            if !allow { y += 12 }
            func put(_ button: NSButton, _ name: String, _ color: String, _ x: CGFloat) -> CGFloat {
                let title = NSMutableAttributedString(attributedString: GlideLook.words(name, GlideLook.font(13, medium: true), GlideLook.color(color)))
                title.setAlignment(.center, range: NSRange(location: 0, length: title.length))
                button.attributedTitle = title
                let wide = ceil(button.attributedTitle.size().width) + 24
                button.frame = NSRect(x: x, y: y, width: wide, height: 30)
                button.isHidden = false
                card.addSubview(button)
                return x + wide + 6
            }
            let next = put(go, action, "on_accent", 14)
            if allow { _ = put(nope, label("Don't allow"), "text", next) }
            y += 30
        }
        card.frame.size.height = y + 14
        return card.frame.maxY + 8
    }

    /// The time, the steps and the background work, once a second.
    private func pick(_ at: Int) {
        guard work.choices.indices.contains(at) else { return }
        pushEvent(["type": "pick", "at": at])
    }

    private func light(_ by: Int) {
        guard !rows.isEmpty else { return }
        lit = lit < 0 ? (by > 0 ? 0 : rows.count - 1) : (lit + by + rows.count) % rows.count
        for (i, row) in rows.enumerated() { row.lit = i == lit }
        rows[lit].scrollToVisible(rows[lit].bounds)
    }

    private func write(_ turn: GlideTurn, _ top: CGFloat, _ page: NSView) -> CGFloat {
        let w = Self.width
        var y = top
        let text = NSTextField(wrappingLabelWithString: "")
        text.attributedStringValue = GlideLook.words(turn.text, GlideLook.font(14), GlideLook.color("text"), line: 21)
        text.isSelectable = true
        let room = turn.user ? w - 100 : w - 36
        let size = text.cell?.cellSize(forBounds: NSRect(x: 0, y: 0, width: room, height: 4000)) ?? .zero
        let (tw, th) = (ceil(min(size.width, room)), ceil(size.height))
        if turn.user {
            let bubble = box(NSRect(x: w - 14 - tw - 28, y: y, width: tw + 28, height: th + 16), "bubble", min(20, (th + 16) / 2), page)
            text.frame = NSRect(x: 14, y: 8, width: tw, height: th)
            bubble.addSubview(text)
            y += th + 16 + 12
        } else {
            text.frame = NSRect(x: 18, y: y, width: room, height: th)
            page.addSubview(text)
            y += th + 10
        }
        return y
    }

    private func layout(animated: Bool) {
        guard let panel, let chat else { return }
        let empty = turns.isEmpty && question.isEmpty && work.steps.isEmpty
        let shown = empty || (folded && question.isEmpty) ? 0 : min(tall, Self.most)
        // The chat has its full size at once, and the growing window uncovers it.
        chat.isHidden = shown == 0
        chat.hasVerticalScroller = false
        chat.frame = NSRect(x: 0, y: Self.bar, width: Self.width, height: shown)
        chat.contentView.scroll(to: NSPoint(x: 0, y: max(0, tall - shown)))
        let height = Self.bar + shown + (shown > 0 ? 6 : 0)
        var frame = panel.frame
        guard abs(frame.height - height) > 0.5 else { return }
        frame.origin.y = frame.maxY - height
        frame.size.height = height
        guard animated, !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion else {
            panel.setFrame(frame, display: true)
            return panel.invalidateShadow()
        }
        NSAnimationContext.runAnimationGroup({ how in
            how.duration = 0.22
            how.timingFunction = CAMediaTimingFunction(controlPoints: 0.23, 1, 0.32, 1)
            panel.animator().setFrame(frame, display: true)
        }, completionHandler: { panel.invalidateShadow() })
    }

    private func setIcon() {
        let next = !typed.isEmpty && !dictating ? "arrow.up" : busy || asking ? "stop.fill" : "xmark"
        guard next != shownIcon else { return }
        shownIcon = next
        let name = label(next == "stop.fill" ? "Stop" : next == "xmark" ? "Close" : "Send")
        main?.image = NSImage(systemSymbolName: next, accessibilityDescription: name)
        main?.symbolConfiguration = .init(pointSize: next == "stop.fill" ? 11 : 13, weight: .bold)
        main?.toolTip = name
        // Close is quiet. The accent is for the one thing to do.
        main?.layer?.backgroundColor = GlideLook.color(next == "xmark" ? "hover" : "accent").cgColor
        main?.contentTintColor = GlideLook.color(next == "xmark" ? "text" : "on_accent")
    }

    // MARK: what the app calls

    func show(modelsJson: String, selected: String) {
        setOpen(true)
        let info = (try? JSONSerialization.jsonObject(with: Data(modelsJson.utf8))) as? [String: Any]
        DispatchQueue.main.async {
            self.look = info?["theme"] as? [String: Any]
            self.build()
            if GlideLook.take(self.look) || self.shownIcon.isEmpty { self.paint() }
            self.updateModels(modelsJson: modelsJson, selected: selected)
            self.flags = 0
            self.question = ""
            self.action = ""
            self.work = GlideWork()
            self.began = 0
            self.face?.play("idle")
            self.fill()
            self.layout(animated: false)
            self.setIcon()
            guard let panel = self.panel else { return }
            self.sense?.invalidate()
            self.sense = Timer.scheduledTimer(withTimeInterval: 1.2, repeats: true) { [weak self] _ in self?.feel() }
            DispatchQueue.main.async { self.feel() }
            if NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
                panel.makeKeyAndOrderFront(nil)
            } else {
                let rest = panel.frame
                panel.setFrameOrigin(NSPoint(x: rest.minX, y: rest.minY + 10))
                panel.alphaValue = 0
                panel.makeKeyAndOrderFront(nil)
                NSAnimationContext.runAnimationGroup { how in
                    how.duration = 0.2
                    how.timingFunction = CAMediaTimingFunction(controlPoints: 0.23, 1, 0.32, 1)
                    panel.animator().alphaValue = 1
                    panel.animator().setFrameOrigin(rest.origin)
                }
            }
            // Ready to type at once.
            panel.makeFirstResponder(self.field)
            guard self.escMonitors.isEmpty else { return }
            let esc: (NSEvent) -> Void = { ev in
                guard ev.keyCode == 53 else { return }
                let now = ev.timestamp
                if now - self.lastEsc < 1 {
                    self.lastEsc = 0
                    self.pushEvent(["type": "stop"])
                } else {
                    self.lastEsc = now
                }
            }
            if let m = NSEvent.addGlobalMonitorForEvents(matching: .keyDown, handler: esc) { self.escMonitors.append(m) }
            if let m = NSEvent.addLocalMonitorForEvents(matching: .keyDown, handler: { esc($0); return $0 }) { self.escMonitors.append(m) }
        }
    }

    func hide() {
        setOpen(false)
        DispatchQueue.main.async {
            GlideAnnotationOverlay.shared.clear()
            self.escMonitors.forEach(NSEvent.removeMonitor)
            self.escMonitors = []
            self.sense?.invalidate()
            self.sense = nil
            guard let panel = self.panel, panel.isVisible else { return }
            NSAnimationContext.runAnimationGroup({ how in
                how.duration = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion ? 0 : 0.14
                panel.animator().alphaValue = 0
            }, completionHandler: {
                // Opened again before it was gone.
                if self.openState() { panel.alphaValue = 1 } else { panel.orderOut(nil) }
            })
        }
    }

    private var look: [String: Any]?

    private func updateModels(modelsJson: String, selected: String) {
        guard let data = modelsJson.data(using: .utf8), let info = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return }
        models = info["models"] as? [String] ?? []
        labels = info["labels"] as? [String: String] ?? [:]
        if icons.isEmpty {
            for (name, svg) in info["icons"] as? [String: String] ?? [:] {
                guard let image = NSImage(data: Data(svg.utf8)) else { continue }
                image.size = NSSize(width: 16, height: 16)
                image.isTemplate = true
                icons[name] = image
            }
        }
        selectedModel = selected
        thinking = info["thinking"] as? Bool ?? false
        dictating = false
        field?.isEditable = true
        more?.toolTip = label("More")
        more?.setAccessibilityLabel(label("More"))
        wave?.toolTip = label("Voice")
        wave?.setAccessibilityLabel(label("Voice"))
    }

    /// `state` is JSON: the grey hint, the turns and an open question. The turns
    /// are only there when they changed.
    func setState(state: String, transcript: String, flags: Int32, level: Float) {
        guard let info = (try? JSONSerialization.jsonObject(with: Data(state.utf8))) as? [String: Any] else { return }
        DispatchQueue.main.async {
            guard let field = self.field else { return }
            self.flags = flags
            if self.dictating && !transcript.isEmpty {
                field.stringValue = transcript
                field.currentEditor()?.selectedRange = NSRange(location: (transcript as NSString).length, length: 0)
            } else if !transcript.isEmpty && (field.stringValue.isEmpty || field.stringValue == self.lastTranscript) {
                field.stringValue = transcript
                field.currentEditor()?.selectedRange = NSRange(location: (transcript as NSString).length, length: 0)
            } else if transcript.isEmpty && !self.lastTranscript.isEmpty && field.stringValue == self.lastTranscript {
                field.stringValue = ""
            }
            self.lastTranscript = transcript
            let hint = info["hint"] as? String ?? ""
            if field.placeholderAttributedString?.string != hint {
                if !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
                    let soft = CATransition()
                    soft.duration = 0.14
                    field.layer?.add(soft, forKey: "hint")
                }
                field.placeholderAttributedString = NSAttributedString(string: hint, attributes: [.font: GlideLook.font(14), .foregroundColor: GlideLook.color("muted")])
            }
            let running = flags & 2 != 0
            let fresh = GlideLook.take(info["theme"] as? [String: Any])
            if fresh { self.paint() }
            if running {
                self.began = 1
            } else if self.began > 0 {
                self.began = 0
                // Done: a happy moment, then calm again.
                self.glad = CACurrentMediaTime()
                DispatchQueue.main.asyncAfter(deadline: .now() + 3.1) { if !self.busy && CACurrentMediaTime() - self.glad >= 3 { self.face?.play("idle") } }
            }
            self.face?.play(self.asking ? "idle" : running ? "work" : CACurrentMediaTime() - self.glad < 3 ? "happy" : "idle")
            var doing = GlideWork()
            doing.steps = info["steps"] as? [[String]] ?? []
            doing.choices = info["choices"] as? [[String]] ?? []
            doing.plan = (info["plan"] as? [[String: Any]] ?? []).map { GlideWork.Part(text: $0["text"] as? String ?? "", done: $0["done"] as? Bool ?? false) }
            doing.jobs = info["jobs"] as? Int ?? 0
            doing.count = info["count"] as? Int ?? 0
            self.wave?.show(level: level, on: flags & 1 != 0, busy: running)
            let ask = info["ask"] as? String ?? ""
            let button = info["button"] as? String ?? ""
            let next = (info["turns"] as? [[String: Any]])?.map { GlideTurn(user: $0["user"] as? Bool ?? false, text: $0["text"] as? String ?? "") } ?? self.turns
            if next != self.turns || ask != self.question || button != self.action || doing != self.work || fresh {
                if next.count > self.turns.count { self.folded = false }
                self.turns = next
                self.question = ask
                self.action = button
                self.work = doing
                self.fill()
                self.layout(animated: true)
            }
            self.setIcon()
        }
    }

    func controlTextDidChange(_ obj: Notification) { setIcon() }

    /// Escape in an empty field closes the panel.
    func control(_ control: NSControl, textView: NSTextView, doCommandBy command: Selector) -> Bool {
        if !rows.isEmpty && typed.isEmpty {
            switch command {
            case #selector(NSResponder.moveDown(_:)), #selector(NSResponder.insertTab(_:)): light(1); return true
            case #selector(NSResponder.moveUp(_:)), #selector(NSResponder.insertBacktab(_:)): light(-1); return true
            case #selector(NSResponder.insertNewline(_:)) where lit >= 0: pick(lit); return true
            default: break
            }
        }
        guard command == #selector(NSResponder.cancelOperation(_:)), !busy, !asking else { return false }
        if typed.isEmpty { closeAll() } else { field?.stringValue = ""; setIcon() }
        return true
    }

    @objc private func allow() { pushEvent(["type": "confirm", "yes": true]) }

    @objc private func deny() { pushEvent(["type": "confirm", "yes": false]) }

    @objc private func pressMain() {
        if shownIcon == "arrow.up" {
            submit()
        } else if asking || busy {
            pushEvent(["type": "stop"])
        } else {
            closeAll()
        }
    }

    /// Also while it works: the new words change what it does.
    @objc private func submit() {
        guard let field else { return }
        let text = typed
        if text.isEmpty { return }
        if dictating { copyText(); return }
        field.stringValue = ""
        releaseKeys()
        setIcon()
        pushEvent(["type": "submit", "text": text])
    }
}

/// Whether an app with this name is on this Mac.
private func hasApp(_ name: String) -> Bool {
    let want = name.lowercased()
    if NSWorkspace.shared.runningApplications.contains(where: { $0.activationPolicy == .regular && $0.localizedName?.lowercased() == want }) { return true }
    let home = NSHomeDirectory()
    for dir in ["/Applications", "/System/Applications", "/System/Applications/Utilities", "/Applications/Utilities", home + "/Applications", "/System/Library/CoreServices", "/System/Volumes/Preboot/Cryptexes/App/System/Applications"] {
        if (try? FileManager.default.contentsOfDirectory(atPath: dir))?.contains(where: { $0.lowercased() == want + ".app" }) == true { return true }
    }
    return false
}

/// What only AppKit can do. Reading, clicking and typing are in `src/desktop`.
private func show(_ dict: [String: Any]) -> Bool {
    let label = dict["label"] as? String
    let number = { (key: String) in (dict[key] as? NSNumber).map { CGFloat($0.doubleValue) } }
    let size = CGDisplayBounds(CGMainDisplayID()).size
    /// Values over 1 are points.
    func share(_ x: String, _ y: String) -> (CGFloat, CGFloat)? {
        guard let a = number(x), let b = number(y) else { return nil }
        let points = a > 1 || b > 1
        return (min(1, max(0, points ? a / max(1, size.width) : a)), min(1, max(0, points ? b / max(1, size.height) : b)))
    }
    switch dict["op"] as? String ?? "" {
    case "activity":
        GlideAnnotationOverlay.shared.point(to: nil, label: label)
    case "pointer":
        guard let at = share("x", "y") else { return false }
        let to = share("to_x", "to_y")
        GlideAnnotationOverlay.shared.point(to: to ?? at, via: to == nil ? nil : at, label: label, click: dict["click"] as? Bool ?? false, hold: dict["hold"] as? Bool, time: Double(number("ms") ?? 0) / 1000)
    case "capturing":
        GlideAnnotationOverlay.shared.setCapturing(dict["on"] as? Bool ?? false)
    case "release":
        let work = { GlideHUDController.shared.releaseKeys() }
        if Thread.isMainThread { work(); break }
        // Never waits long: a busy window must not hold up the hands.
        let done = DispatchSemaphore(value: 0)
        DispatchQueue.main.async { work(); done.signal() }
        _ = done.wait(timeout: .now() + 0.25)
    case "ask_access":
        DispatchQueue.main.async { _ = AXIsProcessTrustedWithOptions([kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: true] as CFDictionary) }
    case "fix_access":
        guard !AXIsProcessTrusted() else { break }
        DispatchQueue.global(qos: .userInitiated).async {
            // An older copy of Vouy can still be in the list. It looks turned on
            // but counts for nothing, so it goes first and this copy is added.
            if let id = Bundle.main.bundleIdentifier {
                let clean = Process()
                clean.executableURL = URL(fileURLWithPath: "/usr/bin/tccutil")
                clean.arguments = ["reset", "Accessibility", id]
                clean.standardOutput = nil
                try? clean.run()
                clean.waitUntilExit()
            }
            DispatchQueue.main.async {
                _ = AXIsProcessTrustedWithOptions([kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: true] as CFDictionary)
                if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility") { NSWorkspace.shared.open(url) }
            }
        }
    case "annotate":
        guard let at = share("x", "y") else { return false }
        GlideAnnotationOverlay.shared.add(kind: dict["kind"] as? String ?? "box", x: at.0, y: at.1, w: number("w") ?? 0.14, h: number("h") ?? 0.08, text: dict["text"] as? String ?? "")
    default:
        return false
    }
    return true
}

@_cdecl("vouy_glide_query")
public func vouyGlideQuery(_ what: UnsafePointer<CChar>?, _ name: UnsafePointer<CChar>?, _ buf: UnsafeMutablePointer<CChar>?, _ cap: Int) -> Int {
    guard let what, let buf, cap > 1 else { return 0 }
    var answer: [String: Any] = [:]
    switch String(cString: what) {
    case "has_app": answer = ["ok": hasApp(name.map { String(cString: $0) } ?? "")]
    default: return 0
    }
    guard let data = try? JSONSerialization.data(withJSONObject: answer), data.count < cap else { return 0 }
    data.withUnsafeBytes { _ = memcpy(buf, $0.baseAddress!, data.count) }
    buf[data.count] = 0
    return data.count
}

@_cdecl("vouy_glide_hud_show")
public func vouyGlideHudShow(_ modelsJson: UnsafePointer<CChar>?, _ selected: UnsafePointer<CChar>?) {
    let m = modelsJson.map { String(cString: $0) } ?? "[]"
    let s = selected.map { String(cString: $0) } ?? ""
    GlideHUDController.shared.show(modelsJson: m, selected: s)
}

@_cdecl("vouy_glide_hud_hide")
public func vouyGlideHudHide() {
    GlideHUDController.shared.hide()
}

@_cdecl("vouy_glide_hud_is_open")
public func vouyGlideHudIsOpen() -> Int32 {
    return GlideHUDController.shared.openState() ? 1 : 0
}

@_cdecl("vouy_glide_hud_set_state")
public func vouyGlideHudSetState(_ status: UnsafePointer<CChar>?, _ transcript: UnsafePointer<CChar>?, _ flags: Int32, _ level: Float) {
    let st = status.map { String(cString: $0) } ?? ""
    let tr = transcript.map { String(cString: $0) } ?? ""
    GlideHUDController.shared.setState(state: st, transcript: tr, flags: flags, level: level)
}

@_cdecl("vouy_glide_hud_poll_event")
public func vouyGlideHudPollEvent(_ buf: UnsafeMutablePointer<CChar>?, _ cap: Int) -> Int {
    guard let ev = GlideHUDController.shared.popEvent(), let buf = buf, cap > 1 else { return 0 }
    let utf8 = Array(ev.utf8)
    let n = min(utf8.count, cap - 1)
    if n > 0 {
        _ = utf8.withUnsafeBytes { ptr in memcpy(buf, ptr.baseAddress!, n) }
    }
    buf[n] = 0
    return n
}

@_cdecl("vouy_glide_exec_action")
public func vouyGlideExecAction(_ jsonPtr: UnsafePointer<CChar>?) -> Int32 {
    guard let jsonPtr = jsonPtr,
          let data = String(cString: jsonPtr).data(using: .utf8),
          let dict = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return 0 }
    return show(dict) ? 1 : 0
}

@_cdecl("vouy_glide_clear_annotations")
public func vouyGlideClearAnnotations() {
    GlideAnnotationOverlay.shared.clear()
}

@_cdecl("vouy_glide_on_event")
public func vouyGlideOnEvent(_ call: (@convention(c) () -> Void)?) {
    GlideHUDController.shared.setWake(call)
}

/// Keeps one clip of the furry Vouy: `count` square pictures of `side` pixels,
/// one after the other, as plain RGBA.
@_cdecl("vouy_glide_furry")
public func vouyGlideFurry(_ name: UnsafePointer<CChar>?, _ px: UnsafePointer<UInt8>?, _ side: Int32, _ count: Int32, _ fps: Int32) {
    guard let name, let px, side > 0, count > 0 else { return }
    let (side, one) = (Int(side), Int(side) * Int(side) * 4)
    let frames: [CGImage] = (0..<Int(count)).compactMap { i in
        guard let source = CGDataProvider(data: Data(bytes: px + i * one, count: one) as CFData) else { return nil }
        return CGImage(width: side, height: side, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: side * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue), provider: source, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
    }
    if !frames.isEmpty { Furry.keep(String(cString: name), frames, Double(fps)) }
}

/// Adds one of the app's fonts for this process.
@_cdecl("vouy_glide_font")
public func vouyGlideFont(_ data: UnsafePointer<UInt8>?, _ len: Int) {
    guard let data, len > 0, let provider = CGDataProvider(data: Data(bytes: data, count: len) as CFData), let font = CGFont(provider) else { return }
    CTFontManagerRegisterGraphicsFont(font, nil)
}
