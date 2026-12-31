import UserNotifications
import WidgetKit

final class Notify: UNNotificationServiceExtension {
    private var finish: ((UNNotificationContent) -> Void)?
    private var plain: UNNotificationContent?

    override func didReceive(_ request: UNNotificationRequest, withContentHandler contentHandler: @escaping (UNNotificationContent) -> Void) {
        finish = contentHandler
        plain = request.content
        guard let content = request.content.mutableCopy() as? UNMutableNotificationContent, let note = Seal.open(content.userInfo) else {
            return contentHandler(request.content)
        }
        let text = { (key: String) in note[key] as? String ?? "" }
        if !text("title").isEmpty { content.title = text("title") }
        content.body = text("body")
        let task = [text("server"), text("session")].filter { !$0.isEmpty }.joined(separator: "/")
        if !text("session").isEmpty { content.threadIdentifier = task }
        let options = note["options"] as? [[String: Any]] ?? []
        let easy = options.contains { $0["kind"] as? String == "allow_once" } && note["cut"] as? Bool != true && !text("ask").isEmpty
        switch text("kind") {
        case "ask": content.categoryIdentifier = easy ? "ASK" : ""
        case "done", "failed": content.categoryIdentifier = text("session").isEmpty ? "" : "reply"
        default: content.categoryIdentifier = ""
        }
        if !text("session").isEmpty, var board = Board.load() {
            board.heard(id: task, kind: text("kind"), title: text("title"))
            board.save()
            content.badge = NSNumber(value: board.need.count)
            WidgetCenter.shared.reloadAllTimelines()
        }
        contentHandler(content)
    }

    override func serviceExtensionTimeWillExpire() {
        if let finish, let plain { finish(plain) }
    }
}
