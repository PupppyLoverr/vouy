import UIKit

@MainActor final class Stage {
    let window: UIWindow
    let send: (Event) -> [Cmd]

    init(window: UIWindow, send: @escaping (Event) -> [Cmd]) {
        self.window = window
        self.send = send
        let root = UIViewController()
        root.view.backgroundColor = .black
        window.rootViewController = root
    }

    func run(_ cmds: [Cmd]) {}

    func room() -> Room {
        let size = window.bounds.size
        let safe = window.safeAreaInsets
        return Room(w: Float(size.width), h: Float(size.height), top: Float(safe.top), right: Float(safe.right), bottom: Float(safe.bottom), left: Float(safe.left))
    }
}
