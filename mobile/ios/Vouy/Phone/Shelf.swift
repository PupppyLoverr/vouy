import Foundation
import WidgetKit

enum Shelf {
    static func save(_ json: String) {
        guard let data = json.data(using: .utf8), var board = try? JSONDecoder().decode(Board.self, from: data), let url = Board.url() else { return }
        if var mate = board.mate, !mate.picture.isEmpty, !mate.picture.hasPrefix("/") {
            let name = mate.picture.replacingOccurrences(of: "asset:", with: "")
            if let source = Bundle.main.url(forResource: name, withExtension: "webp") {
                let target = url.deletingLastPathComponent().appendingPathComponent("\(name).webp")
                if !FileManager.default.fileExists(atPath: target.path) { try? FileManager.default.copyItem(at: source, to: target) }
                mate.picture = target.lastPathComponent
            }
            board.mate = mate
        }
        board.at = Date().timeIntervalSince1970
        guard let out = try? JSONEncoder().encode(board) else { return }
        try? out.write(to: url, options: .atomic)
        WidgetCenter.shared.reloadAllTimelines()
        ControlCenter.shared.reloadAllControls()
    }
}
