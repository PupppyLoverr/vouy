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

    var state: TaskActivity.ContentState {
        TaskActivity.ContentState(title: title, line: line, mood: mood, steps: steps, step: step, part: part, started: started, ended: ended)
    }
}
