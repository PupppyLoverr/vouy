import Foundation
import WebKit

@MainActor enum Fence {
    static var made: WKContentRuleList?

    nonisolated static func rules() -> String {
        let homes = [#"localhost"#, #"127\.0\.0\.1"#, #"\[::1\]"#]
        let tops = homes.map { "^https?://" + $0 + "[:/]" }
        let kinds = ["document", "popup", "script", "style-sheet", "image", "font", "media", "svg-document", "fetch", "websocket", "ping", "other"]
        let all: [[String: Any]] = homes.map { home in
            ["trigger": ["url-filter": "^[a-z]+://([^/@]*@)?" + home + "[:/]", "resource-type": kinds, "unless-top-url": tops], "action": ["type": "block"]]
        }
        return (try? JSONSerialization.data(withJSONObject: all)).flatMap { String(data: $0, encoding: .utf8) } ?? "[]"
    }

    nonisolated static func home(_ url: String) -> Bool {
        guard let host = URL(string: url)?.host()?.lowercased() else { return false }
        return ["localhost", "127.0.0.1", "::1", "[::1]"].contains(host)
    }

    static func list() async throws -> WKContentRuleList? {
        if let made { return made }
        made = try await WKContentRuleListStore.default()?.compileContentRuleList(forIdentifier: "vouy-sites-at-home", encodedContentRuleList: rules())
        return made
    }

    static func put(_ content: WKUserContentController) {
        if let made { return content.add(made) }
        Task { @MainActor in
            if let list = try? await list() { content.add(list) }
        }
    }
}
