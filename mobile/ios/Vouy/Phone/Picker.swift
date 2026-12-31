import ImageIO
import PhotosUI
import UIKit
import UniformTypeIdentifiers
import VisionKit

@MainActor final class Picker: NSObject, PHPickerViewControllerDelegate, UIImagePickerControllerDelegate, UINavigationControllerDelegate, UIDocumentPickerDelegate, VNDocumentCameraViewControllerDelegate {
    weak var phone: Phone?

    private var folder: URL {
        let url = (phone?.cache ?? FileManager.default.temporaryDirectory).appendingPathComponent("picked", isDirectory: true)
        try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        return url
    }

    func pick(_ source: Source, many: Bool) {
        guard let top = phone?.top else { return done([]) }
        switch source {
        case .photos:
            var config = PHPickerConfiguration()
            config.selectionLimit = many ? 10 : 1
            config.filter = .any(of: [.images, .videos, .screenshots])
            config.preferredAssetRepresentationMode = .compatible
            let picker = PHPickerViewController(configuration: config)
            picker.delegate = self
            top.present(picker, animated: true)
        case .camera:
            guard UIImagePickerController.isSourceTypeAvailable(.camera) else { return done([]) }
            let picker = UIImagePickerController()
            picker.sourceType = .camera
            picker.delegate = self
            top.present(picker, animated: true)
        case .files:
            let picker = UIDocumentPickerViewController(forOpeningContentTypes: [.item], asCopy: true)
            picker.allowsMultipleSelection = many
            picker.delegate = self
            top.present(picker, animated: true)
        case .scan:
            guard VNDocumentCameraViewController.isSupported else { return done([]) }
            let scanner = VNDocumentCameraViewController()
            scanner.delegate = self
            top.present(scanner, animated: true)
        case .paste:
            done(pasted())
        }
    }

    private func done(_ files: [Picked]) {
        phone?.send(.files(files: files))
    }

    private func keep(_ data: Data, name: String) -> Picked? {
        let url = unique(name)
        guard (try? data.write(to: url)) != nil else { return nil }
        return picked(url)
    }

    private func keep(copy source: URL) -> Picked? {
        if let kind = UTType(filenameExtension: source.pathExtension), kind.conforms(to: .image), ![UTType.jpeg, .png, .gif, .webP].contains(where: { kind.conforms(to: $0) }),
           let made = Picker.jpeg(source, to: unique(source.deletingPathExtension().lastPathComponent + ".jpg")) {
            return picked(made)
        }
        let url = unique(source.lastPathComponent)
        guard (try? FileManager.default.copyItem(at: source, to: url)) != nil else { return nil }
        return picked(url)
    }

    private func unique(_ name: String) -> URL {
        let clean = name.isEmpty ? "file" : name.replacingOccurrences(of: "/", with: "-")
        let dir = folder.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir.appendingPathComponent(clean)
    }

    private func picked(_ url: URL) -> Picked {
        let size = (try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
        let mime = UTType(filenameExtension: url.pathExtension)?.preferredMIMEType ?? "application/octet-stream"
        return Picked(name: url.lastPathComponent, mime: mime, path: url.path, size: UInt64(size))
    }

    private func pasted() -> [Picked] {
        let board = UIPasteboard.general
        var out: [Picked] = []
        for (n, image) in (board.images ?? []).enumerated() {
            let base = n == 0 ? "Pasted image" : "Pasted image \(n + 1)"
            let clear = image.cgImage.map { ![.none, .noneSkipFirst, .noneSkipLast].contains($0.alphaInfo) } ?? false
            let data = clear ? image.pngData() : Picker.flat(image)
            if let data, let file = keep(data, name: base + (clear ? ".png" : ".jpg")) { out.append(file) }
        }
        for url in board.urls ?? [] where url.isFileURL {
            if let file = keep(copy: url) { out.append(file) }
        }
        if out.isEmpty, let text = board.string, !text.isEmpty, let file = keep(Data(text.utf8), name: "Pasted text.txt") {
            out.append(file)
        }
        return out
    }

    nonisolated func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
        nonisolated(unsafe) let providers = results.map(\.itemProvider)
        MainActor.assumeIsolated {
            picker.dismiss(animated: true)
            guard !providers.isEmpty else { return done([]) }
            let folder = self.folder
            let batch = Batch(left: providers.count)
            for provider in providers {
                Self.load(provider, into: folder) { url in
                    Task { @MainActor in
                        if let url { batch.out.append(self.picked(url)) }
                        batch.left -= 1
                        if batch.left == 0 { self.done(batch.out) }
                    }
                }
            }
        }
    }

    nonisolated private static func load(_ provider: NSItemProvider, into folder: URL, then: @escaping @Sendable (URL?) -> Void) {
        let type = provider.registeredContentTypes.first { $0.conforms(to: .movie) } ?? provider.registeredContentTypes.first { $0.conforms(to: .image) } ?? .data
        let name = provider.suggestedName ?? "Photo"
        _ = provider.loadFileRepresentation(for: type, openInPlace: false) { @Sendable url, _, _ in
            guard let url else { return then(nil) }
            let dir = folder.appendingPathComponent(UUID().uuidString, isDirectory: true)
            try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            let ext = url.pathExtension.isEmpty ? (type.preferredFilenameExtension ?? "") : url.pathExtension
            let kind = UTType(filenameExtension: ext) ?? type
            if kind.conforms(to: .image), !kind.conforms(to: .png), !kind.conforms(to: .gif), let made = Picker.jpeg(url, to: dir.appendingPathComponent("\(name).jpg")) {
                return then(made)
            }
            let target = dir.appendingPathComponent(ext.isEmpty ? name : "\(name).\(ext)")
            then((try? FileManager.default.copyItem(at: url, to: target)) != nil ? target : nil)
        }
    }

    nonisolated static func jpeg(_ source: URL, to target: URL) -> URL? {
        guard let from = CGImageSourceCreateWithURL(source as CFURL, nil) else { return nil }
        let options = [kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceCreateThumbnailWithTransform: true, kCGImageSourceShouldCacheImmediately: true, kCGImageSourceThumbnailMaxPixelSize: 4096] as CFDictionary
        guard let image = CGImageSourceCreateThumbnailAtIndex(from, 0, options), let out = CGImageDestinationCreateWithURL(target as CFURL, UTType.jpeg.identifier as CFString, 1, nil) else { return nil }
        CGImageDestinationAddImage(out, image, [kCGImageDestinationLossyCompressionQuality: 0.88] as CFDictionary)
        return CGImageDestinationFinalize(out) ? target : nil
    }

    nonisolated static func flat(_ image: UIImage) -> Data? {
        let w = image.size.width * image.scale, h = image.size.height * image.scale
        guard w > 0, h > 0 else { return nil }
        let k = min(1, 4096 / max(w, h))
        let size = CGSize(width: (w * k).rounded(), height: (h * k).rounded())
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.opaque = true
        return UIGraphicsImageRenderer(size: size, format: format).jpegData(withCompressionQuality: 0.88) { _ in
            image.draw(in: CGRect(origin: .zero, size: size))
        }
    }

    private func kept(_ data: Data?, name: String) {
        done(data.flatMap { keep($0, name: name) }.map { [$0] } ?? [])
    }

    nonisolated func imagePickerController(_ picker: UIImagePickerController, didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]) {
        let image = info[.originalImage] as? UIImage
        MainActor.assumeIsolated {
            picker.dismiss(animated: true)
            guard let image else { return done([]) }
            let got = Hold(value: image)
            Task { @MainActor in
                let data = await Task.detached(priority: .userInitiated) { Picker.flat(got.value) }.value
                self.kept(data, name: "Photo.jpg")
            }
        }
    }

    nonisolated func imagePickerControllerDidCancel(_ picker: UIImagePickerController) {
        MainActor.assumeIsolated {
            picker.dismiss(animated: true)
            done([])
        }
    }

    nonisolated func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
        MainActor.assumeIsolated {
            done(urls.compactMap { url in
                let open = url.startAccessingSecurityScopedResource()
                defer { if open { url.stopAccessingSecurityScopedResource() } }
                return keep(copy: url)
            })
        }
    }

    nonisolated func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
        MainActor.assumeIsolated { done([]) }
    }

    nonisolated func documentCameraViewController(_ controller: VNDocumentCameraViewController, didFinishWith found: VNDocumentCameraScan) {
        nonisolated(unsafe) let scan = found
        MainActor.assumeIsolated {
            controller.dismiss(animated: true)
            let pages = (0..<scan.pageCount).map { scan.imageOfPage(at: $0) }
            let bounds = CGRect(origin: .zero, size: pages.first?.size ?? CGSize(width: 612, height: 792))
            let pdf = UIGraphicsPDFRenderer(bounds: bounds).pdfData { context in
                for page in pages {
                    context.beginPage(withBounds: CGRect(origin: .zero, size: page.size), pageInfo: [:])
                    page.draw(at: .zero)
                }
            }
            done(keep(pdf, name: "Scan.pdf").map { [$0] } ?? [])
        }
    }

    nonisolated func documentCameraViewControllerDidCancel(_ controller: VNDocumentCameraViewController) {
        MainActor.assumeIsolated {
            controller.dismiss(animated: true)
            done([])
        }
    }

    nonisolated func documentCameraViewController(_ controller: VNDocumentCameraViewController, didFailWithError error: Error) {
        MainActor.assumeIsolated {
            controller.dismiss(animated: true)
            done([])
        }
    }
}

@MainActor final class Batch {
    var left: Int
    var out: [Picked] = []

    init(left: Int) {
        self.left = left
    }
}
