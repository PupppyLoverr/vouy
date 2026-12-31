import Foundation
import SceneKit
import simd
import UIKit

enum Glb {
    struct Parts {
        let json: [String: Any]
        let bin: Data
    }

    static func split(_ data: Data) -> Parts? {
        let bytes = [UInt8](data)
        guard bytes.count >= 20, word(bytes, 0) == 0x4654_6C67, word(bytes, 4) == 2 else { return nil }
        var at = 12
        var json: [String: Any]?
        var bin = Data()
        while at + 8 <= bytes.count {
            let size = Int(word(bytes, at))
            let kind = word(bytes, at + 4)
            let from = at + 8
            guard size >= 0, from + size <= bytes.count else { return nil }
            let chunk = Data(bytes[from ..< from + size])
            if kind == 0x4E4F_534A {
                json = (try? JSONSerialization.jsonObject(with: chunk)) as? [String: Any]
            } else if kind == 0x004E_4942 {
                bin = chunk
            }
            at = from + size
        }
        guard let json else { return nil }
        return Parts(json: json, bin: bin)
    }

    static func word(_ b: [UInt8], _ i: Int) -> UInt32 {
        UInt32(b[i]) | UInt32(b[i + 1]) << 8 | UInt32(b[i + 2]) << 16 | UInt32(b[i + 3]) << 24
    }

    static func list(_ j: [String: Any], _ key: String) -> [[String: Any]] {
        j[key] as? [[String: Any]] ?? []
    }

    static func num(_ v: Any?) -> Double? {
        (v as? NSNumber)?.doubleValue
    }

    static func floats(_ v: Any?) -> [Float]? {
        (v as? [Any])?.compactMap { num($0).map(Float.init) }
    }

    struct Read {
        let data: Data
        let count: Int
        let width: Int
        let kind: Int
        let normal: Bool
    }

    static func accessor(_ p: Parts, _ index: Int) -> Read? {
        let accessors = list(p.json, "accessors")
        let views = list(p.json, "bufferViews")
        guard index >= 0, index < accessors.count else { return nil }
        let a = accessors[index]
        guard let count = num(a["count"]).map(Int.init), let kind = num(a["componentType"]).map(Int.init), let type = a["type"] as? String else { return nil }
        let width = ["SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4][type] ?? 0
        let size = [5120: 1, 5121: 1, 5122: 2, 5123: 2, 5125: 4, 5126: 4][kind] ?? 0
        guard width > 0, size > 0, count > 0, let vi = num(a["bufferView"]).map(Int.init), vi >= 0, vi < views.count else { return nil }
        let v = views[vi]
        let start = Int(num(v["byteOffset"]) ?? 0) + Int(num(a["byteOffset"]) ?? 0)
        let stride = Int(num(v["byteStride"]) ?? 0)
        let element = width * size
        let step = stride > 0 ? stride : element
        let end = start + step * (count - 1) + element
        guard start >= 0, end <= p.bin.count else { return nil }
        var out = Data(capacity: element * count)
        p.bin.withUnsafeBytes { raw in
            for i in 0 ..< count {
                let from = start + i * step
                out.append(contentsOf: UnsafeRawBufferPointer(rebasing: raw[from ..< from + element]))
            }
        }
        return Read(data: out, count: count, width: width, kind: kind, normal: a["normalized"] as? Bool ?? false)
    }

    static func indices(_ r: Read) -> [UInt32] {
        r.data.withUnsafeBytes { (raw: UnsafeRawBufferPointer) -> [UInt32] in
            switch r.kind {
            case 5121: return raw.bindMemory(to: UInt8.self).map(UInt32.init)
            case 5123: return raw.bindMemory(to: UInt16.self).map(UInt32.init)
            case 5125: return Array(raw.bindMemory(to: UInt32.self))
            default: return []
            }
        }
    }

    static func geometry(_ p: Parts, _ prim: [String: Any]) -> SCNGeometry? {
        guard let attrs = prim["attributes"] as? [String: Any], let pi = num(attrs["POSITION"]).map(Int.init), let pos = accessor(p, pi), pos.kind == 5126, pos.width == 3 else { return nil }
        let mode = Int(num(prim["mode"]) ?? 4)
        guard mode == 4 else { return nil }
        var points = pos.data
        var normals: Data?
        var marks: Data?
        if let ni = num(attrs["NORMAL"]).map(Int.init), let n = accessor(p, ni), n.kind == 5126, n.width == 3, n.count == pos.count { normals = n.data }
        if let ti = num(attrs["TEXCOORD_0"]).map(Int.init), let t = accessor(p, ti), t.kind == 5126, t.width == 2, t.count == pos.count { marks = t.data }
        var list: [UInt32]
        if let ii = num(prim["indices"]).map(Int.init), let r = accessor(p, ii) {
            list = indices(r).filter { Int($0) < pos.count }
        } else {
            list = (0 ..< UInt32(pos.count)).map { $0 }
        }
        list = Array(list.prefix(list.count / 3 * 3))
        guard !list.isEmpty else { return nil }
        if normals == nil {
            let made = faceted(points, marks, list)
            (points, normals, marks) = (made.points, made.normals, made.marks)
            list = (0 ..< UInt32(list.count)).map { $0 }
        }
        var sources = [source(points, .vertex, 3)]
        if let normals { sources.append(source(normals, .normal, 3)) }
        if let marks { sources.append(source(marks, .texcoord, 2)) }
        let element = SCNGeometryElement(indices: list, primitiveType: .triangles)
        let g = SCNGeometry(sources: sources, elements: [element])
        g.firstMaterial = material(p, prim)
        return g
    }

    static func source(_ data: Data, _ what: SCNGeometrySource.Semantic, _ width: Int) -> SCNGeometrySource {
        SCNGeometrySource(data: data, semantic: what, vectorCount: data.count / (width * 4), usesFloatComponents: true, componentsPerVector: width, bytesPerComponent: 4, dataOffset: 0, dataStride: width * 4)
    }

    static func faceted(_ points: Data, _ marks: Data?, _ list: [UInt32]) -> (points: Data, normals: Data, marks: Data?) {
        let from = points.withUnsafeBytes { Array($0.bindMemory(to: Float.self)) }
        let spots = marks?.withUnsafeBytes { Array($0.bindMemory(to: Float.self)) }
        var out: [Float] = []
        var turned: [Float] = []
        var marked: [Float] = []
        out.reserveCapacity(list.count * 3)
        turned.reserveCapacity(list.count * 3)
        marked.reserveCapacity(spots == nil ? 0 : list.count * 2)
        func corner(_ i: Int) -> SIMD3<Float> {
            let k = Int(list[i]) * 3
            return SIMD3(from[k], from[k + 1], from[k + 2])
        }
        for i in stride(from: 0, to: list.count, by: 3) {
            let (a, b, c) = (corner(i), corner(i + 1), corner(i + 2))
            let across = simd_cross(b - a, c - a)
            let long = simd_length(across)
            let n = long > 0 ? across / long : SIMD3<Float>(0, 1, 0)
            for q in [a, b, c] {
                out.append(contentsOf: [q.x, q.y, q.z])
                turned.append(contentsOf: [n.x, n.y, n.z])
            }
            if let spots {
                for j in i ..< i + 3 {
                    let k = Int(list[j]) * 2
                    marked.append(contentsOf: [spots[k], spots[k + 1]])
                }
            }
        }
        let pack = { (v: [Float]) in v.withUnsafeBufferPointer { Data(buffer: $0) } }
        return (pack(out), pack(turned), spots == nil ? nil : pack(marked))
    }

    static func material(_ p: Parts, _ prim: [String: Any]) -> SCNMaterial {
        let m = SCNMaterial()
        m.lightingModel = .physicallyBased
        m.diffuse.contents = UIColor(white: 0.8, alpha: 1)
        m.isDoubleSided = true
        let all = list(p.json, "materials")
        guard let mi = num(prim["material"]).map(Int.init), mi >= 0, mi < all.count else { return m }
        let pbr = all[mi]["pbrMetallicRoughness"] as? [String: Any] ?? [:]
        if let c = floats(pbr["baseColorFactor"]), c.count == 4 {
            m.diffuse.contents = UIColor(red: CGFloat(c[0]), green: CGFloat(c[1]), blue: CGFloat(c[2]), alpha: CGFloat(c[3]))
        }
        if let tex = pbr["baseColorTexture"] as? [String: Any], let ti = num(tex["index"]).map(Int.init), let image = texture(p, ti) {
            m.diffuse.contents = image
        }
        m.metalness.contents = NSNumber(value: num(pbr["metallicFactor"]) ?? 1)
        m.roughness.contents = NSNumber(value: num(pbr["roughnessFactor"]) ?? 1)
        return m
    }

    static func texture(_ p: Parts, _ index: Int) -> CGImage? {
        let textures = list(p.json, "textures")
        let images = list(p.json, "images")
        let views = list(p.json, "bufferViews")
        guard index >= 0, index < textures.count, let si = num(textures[index]["source"]).map(Int.init), si >= 0, si < images.count,
              let vi = num(images[si]["bufferView"]).map(Int.init), vi >= 0, vi < views.count else { return nil }
        let v = views[vi]
        let start = Int(num(v["byteOffset"]) ?? 0)
        let length = Int(num(v["byteLength"]) ?? 0)
        guard start >= 0, length > 0, start + length <= p.bin.count else { return nil }
        guard let source = CGImageSourceCreateWithData(p.bin.subdata(in: start ..< start + length) as CFData, nil) else { return nil }
        return CGImageSourceCreateImageAtIndex(source, 0, nil)
    }

    static func node(_ p: Parts, _ index: Int, _ meshes: [SCNNode?], _ depth: Int) -> SCNNode {
        let n = SCNNode()
        let nodes = list(p.json, "nodes")
        guard depth < 32, index >= 0, index < nodes.count else { return n }
        let j = nodes[index]
        if let m = floats(j["matrix"]), m.count == 16 {
            n.transform = SCNMatrix4(m11: m[0], m12: m[1], m13: m[2], m14: m[3], m21: m[4], m22: m[5], m23: m[6], m24: m[7], m31: m[8], m32: m[9], m33: m[10], m34: m[11], m41: m[12], m42: m[13], m43: m[14], m44: m[15])
        } else {
            if let t = floats(j["translation"]), t.count == 3 { n.position = SCNVector3(t[0], t[1], t[2]) }
            if let r = floats(j["rotation"]), r.count == 4 { n.orientation = SCNQuaternion(r[0], r[1], r[2], r[3]) }
            if let s = floats(j["scale"]), s.count == 3 { n.scale = SCNVector3(s[0], s[1], s[2]) }
        }
        if let mi = num(j["mesh"]).map(Int.init), mi >= 0, mi < meshes.count, let mesh = meshes[mi] {
            n.addChildNode(mesh.clone())
        }
        for kid in (j["children"] as? [Any] ?? []).compactMap({ num($0).map(Int.init) }) {
            n.addChildNode(node(p, kid, meshes, depth + 1))
        }
        return n
    }

    static func scene(_ file: URL) -> SCNScene? {
        guard let data = try? Data(contentsOf: file), let p = split(data) else { return nil }
        let meshes: [SCNNode?] = list(p.json, "meshes").map { mesh in
            let parts = list(mesh, "primitives").compactMap { geometry(p, $0) }
            guard !parts.isEmpty else { return nil }
            let n = SCNNode()
            for g in parts { n.addChildNode(SCNNode(geometry: g)) }
            return n
        }
        let scene = SCNScene()
        let scenes = list(p.json, "scenes")
        let pick = Int(num(p.json["scene"]) ?? 0)
        var roots = (pick >= 0 && pick < scenes.count ? scenes[pick]["nodes"] as? [Any] : nil)?.compactMap { num($0).map(Int.init) } ?? []
        if roots.isEmpty { roots = Array(0 ..< list(p.json, "nodes").count) }
        for r in roots { scene.rootNode.addChildNode(node(p, r, meshes, 0)) }
        if roots.isEmpty {
            for case let m? in meshes { scene.rootNode.addChildNode(m) }
        }
        return scene.rootNode.childNodes.isEmpty ? nil : scene
    }
}
