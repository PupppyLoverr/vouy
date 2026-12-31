import Darwin
import Dispatch
import QuartzCore
import os

@MainActor enum Start {
    private static var link: CADisplayLink?
    private static var target: Tick?
    private static var later: [@MainActor () -> Void] = []
    private static var shown = false
    static var born: Double = 0
    private static let signposts = OSSignposter(subsystem: "uy.vo.mobile", category: .pointsOfInterest)

    static func processAge() -> Double {
        var info = kinfo_proc()
        var size = MemoryLayout<kinfo_proc>.stride
        var name: [Int32] = [CTL_KERN, KERN_PROC, KERN_PROC_PID, getpid()]
        guard sysctl(&name, 4, &info, &size, nil, 0) == 0 else { return 0 }
        let start = info.kp_proc.p_un.__p_starttime
        let began = Double(start.tv_sec) + Double(start.tv_usec) / 1_000_000
        return Date().timeIntervalSince1970 - began
    }

    static func mark(_ what: String, log: Logger) {
        let ms = Int(((CACurrentMediaTime() - (Start.zero ?? CACurrentMediaTime())) * 1000).rounded())
        log.notice("\(what, privacy: .public) \(ms, privacy: .public) ms")
    }

    static var zero: Double?

    static func afterFirstFrame(_ work: @escaping @MainActor () -> Void) {
        if shown { work() } else { later.append(work) }
    }

    static func firstFrame(log: Logger) {
        let begun = zero ?? CACurrentMediaTime() - born
        DispatchQueue.main.async {
            let ms = Int(((CACurrentMediaTime() - begun) * 1000).rounded())
            log.notice("first commit \(ms, privacy: .public) ms")
        }
        let tick = Tick {
            let ms = Int(((CACurrentMediaTime() - begun) * 1000).rounded())
            signposts.emitEvent("first frame")
            log.notice("first frame \(ms, privacy: .public) ms")
            link?.invalidate()
            link = nil
            target = nil
            shown = true
            later.forEach { $0() }
            later = []
        }
        target = tick
        let display = CADisplayLink(target: tick, selector: #selector(Tick.fire))
        display.add(to: .main, forMode: .common)
        link = display
    }
}

final class Tick: NSObject {
    let done: @MainActor () -> Void
    private var seen = 0

    init(_ done: @escaping @MainActor () -> Void) {
        self.done = done
    }

    @MainActor @objc func fire() {
        seen += 1
        if seen == 2 { done() }
    }
}
