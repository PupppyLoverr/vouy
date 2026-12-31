import ActivityKit
import Foundation

@MainActor final class Live {
    func show(_ json: String?) {
        guard let json, let data = json.data(using: .utf8), let note = try? JSONDecoder().decode(LiveNote.self, from: data) else {
            return endAll()
        }
        let content = ActivityContent(state: note.state, staleDate: nil)
        let running = Activity<TaskActivity>.activities
        if let same = running.first(where: { $0.attributes.task == note.task }) {
            Task { await same.update(content) }
            for other in running where other.id != same.id { Task { await other.end(nil, dismissalPolicy: .immediate) } }
            return
        }
        endAll()
        guard ActivityAuthorizationInfo().areActivitiesEnabled else { return }
        _ = try? Activity<TaskActivity>.request(attributes: TaskActivity(task: note.task, link: note.link), content: content, pushType: nil)
    }

    private func endAll() {
        for activity in Activity<TaskActivity>.activities {
            Task { await activity.end(nil, dismissalPolicy: .default) }
        }
    }
}
