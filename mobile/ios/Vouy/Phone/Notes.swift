import UIKit
import UserNotifications

@MainActor final class Notes: NSObject, UNUserNotificationCenterDelegate {
    static let shared = Notes()
    private let center = UNUserNotificationCenter.current()
    private var held: [Event] = []
    private var ready = false
    private var answering: [String: UIBackgroundTaskIdentifier] = [:]
    private var answered: Set<String> = []
    weak var phone: Phone?

    func listen() {
        center.delegate = self
    }

    func start() {
        center.delegate = self
        let allow = UNNotificationAction(identifier: "allow", title: "Allow", options: [.authenticationRequired])
        let deny = UNNotificationAction(identifier: "deny", title: "Don't allow", options: [])
        let reply = UNTextInputNotificationAction(identifier: "reply", title: "Answer", options: [.authenticationRequired], textInputButtonTitle: "Send", textInputPlaceholder: "Answer")
        center.setNotificationCategories([
            UNNotificationCategory(identifier: "ask", actions: [deny, allow], intentIdentifiers: [], options: []),
            UNNotificationCategory(identifier: "ASK", actions: [deny, allow], intentIdentifiers: [], options: []),
            UNNotificationCategory(identifier: "reply", actions: [reply], intentIdentifiers: [], options: []),
        ])
        ready = true
        let early = held
        held = []
        early.forEach { phone?.send($0) }
        guard !Phone.preview else { return }
        center.getNotificationSettings { @Sendable settings in
            guard settings.authorizationStatus == .authorized || settings.authorizationStatus == .provisional else { return }
            Task { @MainActor in UIApplication.shared.registerForRemoteNotifications() }
        }
    }

    func notify(id: String, title: String, body: String, thread: String, actions: Bool) {
        let content = UNMutableNotificationContent()
        content.title = title
        content.body = body
        content.sound = .default
        if !thread.isEmpty { content.threadIdentifier = thread }
        if actions || !thread.isEmpty { content.categoryIdentifier = actions ? "ask" : "reply" }
        content.userInfo = ["id": id]
        center.add(UNNotificationRequest(identifier: id, content: content, trigger: nil))
    }

    nonisolated static func sealed(_ info: [AnyHashable: Any]) -> String? {
        var out: [String: Any] = [:]
        for key in Seal.fields {
            if let value = info[key] { out[key] = value }
        }
        guard out["box"] != nil, let data = try? JSONSerialization.data(withJSONObject: out) else { return nil }
        return String(data: data, encoding: .utf8)
    }

    private func tell(_ event: Event) {
        if ready, let phone { phone.send(event) } else { held.append(event) }
    }

    func forget(_ id: String) {
        center.removeDeliveredNotifications(withIdentifiers: [id])
        center.removePendingNotificationRequests(withIdentifiers: [id])
        center.getDeliveredNotifications { @Sendable shown in
            let same = shown.map(\.request).filter { $0.content.threadIdentifier == id }.map(\.identifier)
            if !same.isEmpty { UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: same) }
        }
        if answering[id] != nil { answered.insert(id) }
    }

    var busy: Bool { !answering.isEmpty }

    private func answer(id: String, action: String, text: String) async {
        let app = UIApplication.shared
        guard answering[id] == nil else { return }
        answering[id] = app.beginBackgroundTask(withName: "Vouy answer") {
            MainActor.assumeIsolated { Notes.shared.done(id) }
        }
        let alone = phone == nil && app.applicationState == .background
        if alone { Alone.send(.note(id: id, action: action, text: text)) } else { tell(.note(id: id, action: action, text: text)) }
        let end = Date().addingTimeInterval(25)
        while answering[id] != nil, !answered.contains(id), Date() < end {
            try? await Task.sleep(for: .milliseconds(300))
            if alone {
                Alone.send(.woke)
            } else if ready, let phone {
                phone.send(.woke)
            }
        }
        done(id)
    }

    private func done(_ id: String) {
        answered.remove(id)
        guard let task = answering.removeValue(forKey: id) else { return }
        if task != .invalid { UIApplication.shared.endBackgroundTask(task) }
        if answering.isEmpty { Alone.settle() }
    }

    func badge(_ n: Int) {
        center.setBadgeCount(n)
    }

    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter, willPresent notification: UNNotification) async -> UNNotificationPresentationOptions {
        [.banner, .list, .sound]
    }

    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse) async {
        let content = response.notification.request.content
        let id = content.userInfo["id"] as? String ?? Notes.sealed(content.userInfo) ?? response.notification.request.identifier
        let text = (response as? UNTextInputNotificationResponse)?.userText ?? ""
        let action: String = switch response.actionIdentifier {
        case UNNotificationDefaultActionIdentifier: "open"
        case UNNotificationDismissActionIdentifier: "dismiss"
        default: response.actionIdentifier
        }
        if ["allow", "deny", "reply"].contains(action) {
            await answer(id: id, action: action, text: text)
        } else {
            await MainActor.run { tell(.note(id: id, action: action, text: text)) }
        }
    }
}
