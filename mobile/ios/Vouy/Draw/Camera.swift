import AVFoundation
import UIKit

final class PreviewView: UIView {
    override class var layerClass: AnyClass { AVCaptureVideoPreviewLayer.self }
    var preview: AVCaptureVideoPreviewLayer { layer as! AVCaptureVideoPreviewLayer }
}

final class CameraItem: ItemView, AVCaptureMetadataOutputObjectsDelegate {
    let shot = PreviewView()
    var session: AVCaptureSession?
    var scanning = false
    var running = false
    var wanted = false
    var light = false
    var last = ""
    var lastAt = Date.distantPast

    override var sort: Sort { .camera }
    override var catches: Bool { true }

    override func show(_ kind: Kind, was: Kind?) {
        guard case .camera(let scan, let on, let light) = kind else { return }
        if slots[3] !== shot { slot(3, shot) }
        shot.isUserInteractionEnabled = false
        shot.backgroundColor = UIColor(red: 0.043, green: 0.043, blue: 0.047, alpha: 1)
        shot.preview.videoGravity = .resizeAspectFill
        shot.layer.cornerRadius = layer.cornerRadius
        shot.layer.maskedCorners = layer.maskedCorners
        shot.clipsToBounds = layer.cornerRadius > 0
        scanning = scan
        wanted = on
        self.light = light
        if on { start() } else { stop() }
        shine()
    }

    func shine() {
        guard running, let device = (session?.inputs.first as? AVCaptureDeviceInput)?.device, device.hasTorch, device.isTorchAvailable else { return }
        let mode: AVCaptureDevice.TorchMode = light ? .on : .off
        guard device.torchMode != mode, (try? device.lockForConfiguration()) != nil else { return }
        device.torchMode = mode
        device.unlockForConfiguration()
    }

    func start() {
        guard !Phone.preview else { return }
        if session == nil {
            switch AVCaptureDevice.authorizationStatus(for: .video) {
            case .authorized:
                build()
            case .notDetermined:
                if UserDefaults.standard.string(forKey: "screen") != nil { return }
                AVCaptureDevice.requestAccess(for: .video) { @Sendable ok in
                    Task { @MainActor [weak self] in
                        guard ok, let self, self.wanted else { return }
                        self.build()
                        self.start()
                    }
                }
                return
            default:
                return
            }
        }
        guard let s = session, !running else { return }
        running = true
        let held = Hold(value: s)
        DispatchQueue.global(qos: .userInitiated).async { @Sendable in
            held.value.startRunning()
            Task { @MainActor [weak self] in self?.shine() }
        }
    }

    func build() {
        guard session == nil else { return }
        let s = AVCaptureSession()
        s.beginConfiguration()
        s.sessionPreset = .high
        if let device = AVCaptureDevice.default(.builtInWideAngleCamera, for: .video, position: .back), let input = try? AVCaptureDeviceInput(device: device), s.canAddInput(input) {
            s.addInput(input)
        }
        let out = AVCaptureMetadataOutput()
        if s.canAddOutput(out) {
            s.addOutput(out)
            out.setMetadataObjectsDelegate(self, queue: .main)
            if out.availableMetadataObjectTypes.contains(.qr) { out.metadataObjectTypes = [.qr] }
        }
        s.commitConfiguration()
        shot.preview.session = s
        session = s
    }

    func stop() {
        guard let s = session, running else { return }
        running = false
        let held = Hold(value: s)
        DispatchQueue.global(qos: .userInitiated).async { held.value.stopRunning() }
    }

    nonisolated func metadataOutput(_ output: AVCaptureMetadataOutput, didOutput metadataObjects: [AVMetadataObject], from connection: AVCaptureConnection) {
        guard let text = metadataObjects.compactMap({ ($0 as? AVMetadataMachineReadableCodeObject)?.stringValue }).first else { return }
        MainActor.assumeIsolated {
            self.found(text)
        }
    }

    func found(_ text: String) {
        guard scanning, let n = item else { return }
        if text == last && Date().timeIntervalSince(lastAt) < 2 { return }
        last = text
        lastAt = Date()
        surface?.did(n.id, .scan(text: text))
    }

    override func recycle() {
        super.recycle()
        wanted = false
        light = false
        stop()
        shot.preview.session = nil
        session = nil
    }
}
