import ActivityKit
import Foundation

struct TaskActivity: ActivityAttributes, Sendable {
    struct ContentState: Codable, Hashable, Sendable {
        var title: String = ""
        var line: String = ""
        var mood: String = "work"
        var steps: Int = 0
        var step: Int = 0
        var part: Double = 0
        var started: Double = 0
        var ended: Double = 0
        var eyes: String?
        var epk: String?
        var n: String?
        var box: String?

        init(title: String = "", line: String = "", mood: String = "work", steps: Int = 0, step: Int = 0, part: Double = 0, started: Double = 0, ended: Double = 0, eyes: String? = nil) {
            (self.title, self.line, self.mood) = (title, line, mood)
            (self.steps, self.step, self.part) = (steps, step, part)
            (self.started, self.ended, self.eyes) = (started, ended, eyes)
        }

        init(from decoder: any Decoder) throws {
            let from = try decoder.container(keyedBy: CodingKeys.self)
            title = try from.decodeIfPresent(String.self, forKey: .title) ?? ""
            line = try from.decodeIfPresent(String.self, forKey: .line) ?? ""
            mood = try from.decodeIfPresent(String.self, forKey: .mood) ?? "work"
            steps = try from.decodeIfPresent(Int.self, forKey: .steps) ?? 0
            step = try from.decodeIfPresent(Int.self, forKey: .step) ?? 0
            part = try from.decodeIfPresent(Double.self, forKey: .part) ?? 0
            started = try from.decodeIfPresent(Double.self, forKey: .started) ?? 0
            ended = try from.decodeIfPresent(Double.self, forKey: .ended) ?? 0
            eyes = try from.decodeIfPresent(String.self, forKey: .eyes)
            epk = try from.decodeIfPresent(String.self, forKey: .epk)
            n = try from.decodeIfPresent(String.self, forKey: .n)
            box = try from.decodeIfPresent(String.self, forKey: .box)
        }

        var shown: ContentState {
            guard let epk, let n, let box else { return self }
            guard let note = Seal.open(epk: epk, nonce: n, box: box) else { return ContentState(title: "Vouy", line: "Working on your task", ended: -1) }
            let state = note["state"] as? String ?? "working"
            let doing = note["doing"] as? String ?? ""
            let (mood, line) = switch state {
            case "waiting": ("need", "Needs your answer")
            case "idle": ("done", "Done")
            case "failed": ("fail", "Stopped. Something went wrong")
            default: ("work", doing.isEmpty ? "Working" : doing)
            }
            let since = (note["since"] as? NSNumber)?.doubleValue ?? 0
            let over = state == "idle" || state == "failed" || since == 0
            return ContentState(title: note["title"] as? String ?? "Vouy", line: line, mood: mood, started: since, ended: over ? -1 : 0)
        }
    }

    var task: String = ""
    var link: String = ""
}

struct LiveNote: Codable, Sendable {
    var task: String = ""
    var link: String = ""
    var title: String = ""
    var line: String = ""
    var mood: String = "work"
    var steps: Int = 0
    var step: Int = 0
    var part: Double = 0
    var started: Double = 0
    var ended: Double = 0
    var eyes: String?

    var state: TaskActivity.ContentState {
        TaskActivity.ContentState(title: title, line: line, mood: mood, steps: steps, step: step, part: part, started: started, ended: ended, eyes: eyes)
    }
}
