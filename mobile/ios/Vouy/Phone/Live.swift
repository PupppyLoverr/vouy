import ActivityKit
import Foundation

@MainActor final class Live {
    func show(_ json: String?) {
        guard let json, let data = json.data(using: .utf8), let note = try? JSONDecoder().decode(LiveNote.self, from: data) else {
            return endAll()
        }
        let content = ActivityContent(state: note.state, staleDate: nil)
        let running = Activity<TaskActivity>.activities
        if let found = running.first(where: { $0.attributes.task == note.task }) {
            nonisolated(unsafe) let same = found
            Task { await same.update(content) }
            for each in running where each.id != same.id {
                nonisolated(unsafe) let other = each
                Task { await other.end(nil, dismissalPolicy: .immediate) }
            }
            return
        }
        endAll()
        guard ActivityAuthorizationInfo().areActivitiesEnabled else { return }
        _ = try? Activity<TaskActivity>.request(attributes: TaskActivity(task: note.task, link: note.link), content: content, pushType: nil)
    }

    private func endAll() {
        for each in Activity<TaskActivity>.activities {
            nonisolated(unsafe) let activity = each
            Task { await activity.end(nil, dismissalPolicy: .default) }
        }
    }
}
