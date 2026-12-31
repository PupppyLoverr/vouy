import Foundation

struct Board: Codable, Hashable, Sendable {
    var need: [Row] = []
    var rows: [Row] = []
    var mate: Mate?
    var busy: Int = 0
    var at: Double = 0

    struct Row: Codable, Hashable, Sendable {
        var id: String = ""
        var title: String = ""
        var mood: String = "work"
        var right: String = ""
        var link: String = ""
        var since: Double = 0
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

    func save() {
        guard let url = Board.url(), let out = try? JSONEncoder().encode(self) else { return }
        try? out.write(to: url, options: .atomic)
    }

    mutating func heard(id: String, kind: String, title: String) {
        let old = rows.first { $0.id == id } ?? need.first { $0.id == id }
        need.removeAll { $0.id == id }
        rows.removeAll { $0.id == id }
        let known = old?.title ?? title
        var row = Row(id: id, title: known, mood: "done", right: "Done", link: "vouy://task/\(id)")
        switch kind {
        case "ask": (row.mood, row.right) = ("need", "Review")
        case "failed": (row.mood, row.right) = ("fail", "Failed")
        default: break
        }
        if old?.mood == "work", busy > 0 { busy -= 1 }
        if kind == "ask" { need.insert(row, at: 0) }
        rows.insert(row, at: 0)
        rows = Array(rows.prefix(3))
        at = Date().timeIntervalSince1970
    }
}
