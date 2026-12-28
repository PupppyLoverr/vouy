import AppKit
import CoreGraphics
import CoreMedia
import CoreVideo
import Foundation
import ScreenCaptureKit
import Vision

/// Glide's eyes: the main screen as a live feed, without Vouy's own windows.
/// Frames only come when something changed, stay in memory, and the newest one
/// is always ready, so nothing waits for a screenshot.
@available(macOS 13.0, *)
private final class GlideEyes: NSObject, SCStreamOutput, SCStreamDelegate {
    static let shared = GlideEyes()
    private let gate = NSCondition()
    private let queue = DispatchQueue(label: "uy.vo.glide.eyes", qos: .userInteractive)
    private var stream: SCStream?
    private var starting = false
    private var wanted = false
    private var newest: CVPixelBuffer?
    private var count: UInt64 = 0

    func start() {
        gate.lock()
        wanted = true
        let go = stream == nil && !starting
        if go { starting = true }
        gate.unlock()
        if go { Task { await self.open() } }
    }

    private func open() async {
        var made: SCStream?
        do {
            let all = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
            if let display = all.displays.first(where: { $0.displayID == CGMainDisplayID() }) ?? all.displays.first {
                let me = all.applications.filter { $0.processID == getpid() }
                let filter = SCContentFilter(display: display, excludingApplications: me, exceptingWindows: [])
                let how = SCStreamConfiguration()
                // One pixel for each point: sharp enough to read, small enough to be quick.
                how.width = display.width
                how.height = display.height
                how.pixelFormat = kCVPixelFormatType_32BGRA
                how.minimumFrameInterval = CMTime(value: 1, timescale: 60)
                how.queueDepth = 5
                how.showsCursor = false
                let s = SCStream(filter: filter, configuration: how, delegate: self)
                try s.addStreamOutput(self, type: .screen, sampleHandlerQueue: queue)
                try await s.startCapture()
                made = s
            }
        } catch { made = nil }
        if !opened(made), let made { try? await made.stopCapture() }
    }

    /// False when it was closed again while it opened.
    private func opened(_ made: SCStream?) -> Bool {
        gate.lock()
        defer { gate.unlock() }
        starting = false
        stream = wanted ? made : nil
        return wanted
    }

    func stop() {
        gate.lock()
        wanted = false
        let old = stream
        stream = nil
        newest = nil
        gate.unlock()
        if let old { Task { try? await old.stopCapture() } }
    }

    func stream(_ stream: SCStream, didStopWithError error: Error) {
        gate.lock()
        if self.stream === stream { self.stream = nil }
        gate.unlock()
    }

    func stream(_ stream: SCStream, didOutputSampleBuffer sample: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .screen, let pixels = CMSampleBufferGetImageBuffer(sample),
              let info = (CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]])?.first,
              let raw = info[.status] as? Int, SCFrameStatus(rawValue: raw) == .complete else { return }
        gate.lock()
        if wanted {
            newest = pixels
            count += 1
            gate.broadcast()
        }
        gate.unlock()
    }

    /// The newest frame after `after`, waiting up to `ms` for one.
    func frame(after: UInt64, ms: Int) -> (CVPixelBuffer, UInt64)? {
        let end = Date().addingTimeInterval(Double(ms) / 1000)
        gate.lock()
        defer { gate.unlock() }
        while newest == nil || count <= after {
            if !gate.wait(until: end) { break }
        }
        guard let newest, count > after else { return nil }
        return (newest, count)
    }
}

@_cdecl("vouy_eyes_start")
public func vouyEyesStart() -> Int32 {
    guard #available(macOS 13.0, *), CGPreflightScreenCaptureAccess() else { return 0 }
    GlideEyes.shared.start()
    return 1
}

@_cdecl("vouy_eyes_stop")
public func vouyEyesStop() {
    if #available(macOS 13.0, *) { GlideEyes.shared.stop() }
}

/// Copies the newest frame as tight BGRA rows. Gives back its number, or 0.
@_cdecl("vouy_eyes_copy")
public func vouyEyesCopy(_ after: UInt64, _ ms: Int32, _ out: UnsafeMutablePointer<UInt8>?, _ cap: Int, _ w: UnsafeMutablePointer<Int32>?, _ h: UnsafeMutablePointer<Int32>?) -> UInt64 {
    guard #available(macOS 13.0, *), let out, let w, let h, let (pixels, number) = GlideEyes.shared.frame(after: after, ms: Int(ms)) else { return 0 }
    CVPixelBufferLockBaseAddress(pixels, .readOnly)
    defer { CVPixelBufferUnlockBaseAddress(pixels, .readOnly) }
    guard let base = CVPixelBufferGetBaseAddress(pixels) else { return 0 }
    let (wide, high, row) = (CVPixelBufferGetWidth(pixels), CVPixelBufferGetHeight(pixels), CVPixelBufferGetBytesPerRow(pixels))
    guard wide * high * 4 <= cap else { return 0 }
    for y in 0..<high { memcpy(out + y * wide * 4, base + y * row, wide * 4) }
    w.pointee = Int32(wide)
    h.pointee = Int32(high)
    return number
}

/// The words on the screen with their places from 0 to 1, read on this Mac.
/// This is how a model that cannot see pictures still sees a game or a canvas.
@_cdecl("vouy_eyes_text")
public func vouyEyesText(_ buf: UnsafeMutablePointer<CChar>?, _ cap: Int) -> Int {
    guard #available(macOS 13.0, *), let buf, let (pixels, _) = GlideEyes.shared.frame(after: 0, ms: 600) else { return 0 }
    let ask = VNRecognizeTextRequest()
    ask.recognitionLevel = .accurate
    ask.usesLanguageCorrection = false
    ask.minimumTextHeight = 0.008
    try? VNImageRequestHandler(cvPixelBuffer: pixels).perform([ask])
    var found: [[String: Any]] = []
    for seen in (ask.results ?? []).prefix(140) {
        guard let best = seen.topCandidates(1).first, best.confidence > 0.3 else { continue }
        let b = seen.boundingBox
        found.append(["name": best.string, "x": b.midX, "y": 1 - b.midY, "w": b.width, "h": b.height])
    }
    guard let data = try? JSONSerialization.data(withJSONObject: found), data.count < cap else { return 0 }
    data.withUnsafeBytes { _ = memcpy(buf, $0.baseAddress!, data.count) }
    return data.count
}
