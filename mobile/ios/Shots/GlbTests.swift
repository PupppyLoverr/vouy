import SceneKit
import XCTest

final class GlbTests: XCTestCase {
    private let box = "Z2xURgIAAACsBAAAoAMAAEpTT057InNjZW5lIjowLCJzY2VuZXMiOlt7Im5vZGVzIjpbMF19XSwiYXNzZXQiOnsidmVyc2lvbiI6IjIuMCIsImdlbmVyYXRvciI6Imh0dHBzOi8vZ2l0aHViLmNvbS9taWtlZGgvdHJpbWVzaCJ9LCJhY2Nlc3NvcnMiOlt7ImNvbXBvbmVudFR5cGUiOjUxMjUsInR5cGUiOiJTQ0FMQVIiLCJidWZmZXJWaWV3IjowLCJjb3VudCI6MzYsIm1heCI6WzddLCJtaW4iOlswXX0seyJjb21wb25lbnRUeXBlIjo1MTI2LCJ0eXBlIjoiVkVDMyIsImJ5dGVPZmZzZXQiOjAsImJ1ZmZlclZpZXciOjEsImNvdW50Ijo4LCJtYXgiOlsxLjAsMC41LDAuMjVdLCJtaW4iOlstMS4wLC0wLjUsLTAuMjVdfV0sIm1lc2hlcyI6W3sibmFtZSI6Imdlb21ldHJ5XzAiLCJleHRyYXMiOnsic2hhcGUiOiJib3giLCJleHRlbnRzIjpbMi4wLDEuMCwwLjVdfSwicHJpbWl0aXZlcyI6W3siYXR0cmlidXRlcyI6eyJQT1NJVElPTiI6MX0sImluZGljZXMiOjAsIm1vZGUiOjQsIm1hdGVyaWFsIjowfV19XSwibWF0ZXJpYWxzIjpbeyJwYnJNZXRhbGxpY1JvdWdobmVzcyI6eyJiYXNlQ29sb3JGYWN0b3IiOlswLjc4NDMxMzcyNTQ5MDE5NjEsMC40NzA1ODgyMzUyOTQxMTc2NCwwLjE1Njg2Mjc0NTA5ODAzOTIsMS4wXSwicm91Z2huZXNzRmFjdG9yIjowLjgsIm1ldGFsbGljRmFjdG9yIjowLjF9LCJkb3VibGVTaWRlZCI6ZmFsc2V9XSwibm9kZXMiOlt7Im5hbWUiOiJib3giLCJtZXNoIjowLCJtYXRyaXgiOlsxLjAsMC4wLDAuMCwwLjAsMC4wLDEuMCwwLjAsMC4wLDAuMCwwLjAsMS4wLDAuMCwwLjAsMC4wLDMuMCwxLjBdfV0sImJ1ZmZlcnMiOlt7ImJ5dGVMZW5ndGgiOjI0MH1dLCJidWZmZXJWaWV3cyI6W3siYnVmZmVyIjowLCJieXRlT2Zmc2V0IjowLCJieXRlTGVuZ3RoIjoxNDR9LHsiYnVmZmVyIjowLCJieXRlT2Zmc2V0IjoxNDQsImJ5dGVMZW5ndGgiOjk2fV19ICAg8AAAAEJJTgABAAAAAwAAAAAAAAAEAAAAAQAAAAAAAAAAAAAAAwAAAAIAAAACAAAABAAAAAAAAAABAAAABwAAAAMAAAAFAAAAAQAAAAQAAAAFAAAABwAAAAEAAAADAAAABwAAAAIAAAAGAAAABAAAAAIAAAACAAAABwAAAAYAAAAGAAAABQAAAAQAAAAHAAAABQAAAAYAAAAAAIC/AAAAvwAAgL4AAIC/AAAAvwAAgD4AAIC/AAAAPwAAgL4AAIC/AAAAPwAAgD4AAIA/AAAAvwAAgL4AAIA/AAAAvwAAgD4AAIA/AAAAPwAAgL4AAIA/AAAAPwAAgD4="

    func testReadsAModel() throws {
        let data = try XCTUnwrap(Data(base64Encoded: box))
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("box.glb")
        try data.write(to: file)
        let scene = try XCTUnwrap(Glb.scene(file))
        var found: SCNNode?
        scene.rootNode.enumerateHierarchy { node, _ in
            if node.geometry != nil { found = node }
        }
        let node = try XCTUnwrap(found)
        let shape = try XCTUnwrap(node.geometry)
        XCTAssertEqual(node.worldTransform.m43, 3, accuracy: 0.001)
        XCTAssertEqual(shape.boundingBox.min.x, -1, accuracy: 0.001)
        XCTAssertEqual(shape.boundingBox.max.y, 0.5, accuracy: 0.001)
        XCTAssertEqual(shape.boundingBox.max.z, 0.25, accuracy: 0.001)
        XCTAssertEqual(shape.elements.first?.primitiveCount, 12)
        let normals = try XCTUnwrap(shape.sources(for: .normal).first)
        XCTAssertEqual(normals.vectorCount, 36)
        let v: [Float] = normals.data.withUnsafeBytes { raw in Array(raw.bindMemory(to: Float.self)) }
        for i in stride(from: 0, to: v.count - 2, by: 3) {
            let x: Float = v[i] * v[i]
            let y: Float = v[i + 1] * v[i + 1]
            let z: Float = v[i + 2] * v[i + 2]
            let long: Float = (x + y + z).squareRoot()
            XCTAssertEqual(long, 1, accuracy: 0.001)
        }
        var red: CGFloat = 0
        (shape.firstMaterial?.diffuse.contents as? UIColor)?.getRed(&red, green: nil, blue: nil, alpha: nil)
        XCTAssertEqual(red, 0.784, accuracy: 0.01)
    }

    func testRefusesABrokenModel() throws {
        let data = try XCTUnwrap(Data(base64Encoded: box))
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("broken.glb")
        for cut in [0, 11, 19, 40, data.count / 2, data.count - 1] {
            try data.prefix(cut).write(to: file)
            XCTAssertNil(Glb.scene(file), "cut at \(cut)")
        }
    }
}
