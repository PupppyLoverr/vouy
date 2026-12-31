import ActivityKit
import Foundation

@MainActor final class Live {
    weak var phone: Phone?
    private var listening: [String: Task<Void, Never>] = [:]

    func show(_ json: String?) {
        guard let json, let data = json.data(using: .utf8), let note = try? JSONDecoder().decode(LiveNote.self, from: data) else {
            return endAll()
        }
        let content = ActivityContent(state: note.state, staleDate: nil)
        let all = Activity<TaskActivity>.activities
        let running = all.filter { $0.activityState == .active || $0.activityState == .stale }
        for each in all where each.attributes.task != note.task || (note.ended == 0 && !running.contains { $0.id == each.id }) { end(each) }
        if let found = running.first(where: { $0.attributes.task == note.task }) {
            nonisolated(unsafe) let same = found
            if note.ended > 0 {
                stop(found.id)
                Task { await same.end(content, dismissalPolicy: .after(.now.addingTimeInterval(15 * 60))) }
            } else {
                listen(found)
                Task { await same.update(content) }
            }
            return
        }
        guard note.ended == 0, ActivityAuthorizationInfo().areActivitiesEnabled else { return }
        let about = TaskActivity(task: note.task, link: note.link)
        if let made = try? Activity<TaskActivity>.request(attributes: about, content: content, pushType: .token) {
            listen(made)
        } else {
            _ = try? Activity<TaskActivity>.request(attributes: about, content: content, pushType: nil)
        }
    }

    private func listen(_ activity: Activity<TaskActivity>) {
        guard listening[activity.id] == nil else { return }
        nonisolated(unsafe) let each = activity
        let task = activity.attributes.task
        listening[activity.id] = Task { [weak self] in
            for await token in each.pushTokenUpdates {
                let hex = token.map { String(format: "%02x", $0) }.joined()
                self?.phone?.send(.liveToken(task: task, token: hex))
            }
        }
    }

    private func stop(_ id: String) {
        listening.removeValue(forKey: id)?.cancel()
    }

    private func end(_ activity: Activity<TaskActivity>) {
        stop(activity.id)
        nonisolated(unsafe) let each = activity
        Task { await each.end(nil, dismissalPolicy: .immediate) }
    }

    private func endAll() {
        Activity<TaskActivity>.activities.forEach(end)
    }
}
