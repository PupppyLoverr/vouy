import Foundation

struct Board: Codable, Hashable, Sendable {
    var need: [Row] = []
    var rows: [Row] = []
    var mate: Mate?
    var at: Double = 0

    struct Row: Codable, Hashable, Sendable {
        var id: String = ""
        var title: String = ""
        var mood: String = "work"
        var right: String = ""
        var link: String = ""
    }

    struct Mate: Codable, Hashable, Sendable {
        var name: String = ""
        var picture: String = ""
        var line: String = ""
        var tint: String = ""
        var link: String = ""
    }

    static let group = "group.uy.vo.mobile"
    static let file = "board.json"

    static func url() -> URL? {
        FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)?.appendingPathComponent(file)
    }

    static func load() -> Board? {
        guard let url = url(), let data = try? Data(contentsOf: url) else { return nil }
        return try? JSONDecoder().decode(Board.self, from: data)
    }
}
