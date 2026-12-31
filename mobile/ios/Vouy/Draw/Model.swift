import ModelIO
import SceneKit
import SceneKit.ModelIO
import UIKit

final class ModelItem: ItemView {
    let stage3 = SCNView(frame: .zero, options: nil)
    var path = ""
    var spin = false
    var ticket = 0

    override var sort: Sort { .model }
    override var catches: Bool { true }

    override init(frame: CGRect) {
        super.init(frame: frame)
        stage3.backgroundColor = .clear
        stage3.allowsCameraControl = true
        stage3.autoenablesDefaultLighting = true
        stage3.antialiasingMode = .multisampling4X
        stage3.rendersContinuously = false
    }

    required init?(coder: NSCoder) {
        nil
    }

    override func show(_ kind: Kind, was: Kind?) {
        guard case .model(let p, let s, let dark) = kind else { return }
        if slots[3] !== stage3 { slot(3, stage3) }
        stage3.overrideUserInterfaceStyle = dark ? .dark : .light
        if p != path {
            path = p
            load(p)
        }
        if s != spin {
            spin = s
            turn()
        }
    }

    func turn() {
        guard let root = stage3.scene?.rootNode.childNode(withName: "vouy", recursively: false) else { return }
        root.removeAction(forKey: "spin")
        if spin && !still {
            root.runAction(.repeatForever(.rotateBy(x: 0, y: .pi * 2, z: 0, duration: 14)), forKey: "spin")
        }
    }

    func load(_ p: String) {
        ticket += 1
        let mine = ticket
        stage3.scene = nil
        Task { [weak self] in
            let file = await ModelItem.local(p)
            let made = await Task.detached(priority: .userInitiated) { () -> Hold<SCNScene?> in
                Hold(value: file.flatMap { ModelItem.read($0) })
            }.value
            guard let self, self.ticket == mine else { return }
            guard let scene = made.value else {
                if let n = self.item { self.surface?.did(n.id, .broke(url: p, code: 0)) }
                return
            }
            self.stage3.scene = scene
            self.turn()
        }
    }

    static func local(_ p: String) async -> URL? {
        if p.hasPrefix("asset:") {
            let name = String(p.dropFirst(6))
            for ext in ["usdz", "usdc", "usda", "glb", "obj", "stl", "scn", "dae"] {
                if let u = Bundle.main.url(forResource: name, withExtension: ext) { return u }
            }
            return nil
        }
        if p.hasPrefix("/") { return URL(fileURLWithPath: p) }
        guard let remote = URL(string: p), remote.scheme == "https" || remote.scheme == "http" else { return nil }
        let ext = remote.pathExtension.isEmpty ? "usdz" : remote.pathExtension
        let dest = FileManager.default.temporaryDirectory.appendingPathComponent("model-\(abs(p.hashValue)).\(ext)")
        if FileManager.default.fileExists(atPath: dest.path) { return dest }
        guard let got = try? await URLSession.shared.download(from: remote) else { return nil }
        try? FileManager.default.moveItem(at: got.0, to: dest)
        return FileManager.default.fileExists(atPath: dest.path) ? dest : nil
    }

    nonisolated static func read(_ file: URL) -> SCNScene? {
        let ext = file.pathExtension.lowercased()
        var scene: SCNScene?
        if ["usdz", "usdc", "usda", "scn", "dae"].contains(ext) {
            scene = try? SCNScene(url: file, options: [.checkConsistency: false])
        }
        if scene == nil, ext == "glb" {
            scene = Glb.scene(file)
        }
        if scene == nil, MDLAsset.canImportFileExtension(ext) {
            let asset = MDLAsset(url: file)
            asset.loadTextures()
            scene = SCNScene(mdlAsset: asset)
        }
        guard let scene else { return nil }
        let holder = SCNNode()
        holder.name = "vouy"
        for child in scene.rootNode.childNodes {
            child.removeFromParentNode()
            holder.addChildNode(child)
        }
        if holder.childNodes(passingTest: { n, _ in n.geometry != nil }).isEmpty { return nil }
        let (lo, hi) = holder.boundingBox
        let size = max(hi.x - lo.x, hi.y - lo.y, hi.z - lo.z)
        if size > 0 {
            let k = 2 / size
            holder.scale = SCNVector3(k, k, k)
            holder.pivot = SCNMatrix4MakeTranslation((lo.x + hi.x) / 2, (lo.y + hi.y) / 2, (lo.z + hi.z) / 2)
        }
        scene.rootNode.addChildNode(holder)
        return scene
    }

    override func recycle() {
        super.recycle()
        ticket += 1
        stage3.scene = nil
        path = ""
        spin = false
    }
}
