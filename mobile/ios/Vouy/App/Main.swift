import QuartzCore
import UIKit
import os

@main
final class AppDelegate: UIResponder, UIApplicationDelegate {
    static var core: Core?

    func application(_ application: UIApplication, didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        Start.born = Start.processAge()
        Start.zero = CACurrentMediaTime() - Start.born
        Start.mark("launched", log: Logger(subsystem: "uy.vo.mobile", category: "start"))
        Notes.shared.listen()
        return true
    }

    func application(_ application: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken deviceToken: Data) {
        let token = deviceToken.map { String(format: "%02x", $0) }.joined()
        Self.core?.send(.token(token: token, sandbox: Self.trial))
    }

    static let trial: Bool = {
        guard let at = Bundle.main.url(forResource: "embedded", withExtension: "mobileprovision"),
              let raw = try? Data(contentsOf: at),
              let text = String(data: raw, encoding: .isoLatin1) else { return false }
        return text.range(of: "<key>aps-environment</key>\\s*<string>development</string>", options: .regularExpression) != nil
    }()
}

final class Scene: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?
    let log = Logger(subsystem: "uy.vo.mobile", category: "start")

    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options connectionOptions: UIScene.ConnectionOptions) {
        guard let scene = scene as? UIWindowScene else { return }
        Start.mark("scene", log: log)
        Alone.leave()
        let window = UIWindow(windowScene: scene)
        self.window = window
        let core: Core
        do {
            core = try Core(window: window)
        } catch {
            log.error("core failed: \(error.localizedDescription, privacy: .public)")
            return
        }
        AppDelegate.core = core
        Start.mark("core ready", log: log)
        let screen = UserDefaults.standard.string(forKey: "screen")
        Phone.preview = screen != nil
        window.makeKeyAndVisible()
        let dark = scene.traitCollection.userInterfaceStyle != .light
        let room = core.stage.room()
        log.notice("room \(room.w, privacy: .public) \(room.h, privacy: .public) \(room.top, privacy: .public) \(room.bottom, privacy: .public)")
        core.send(.turns(turns: Phone.turns()))
        core.send(.start(room: room, dark: dark, still: UIAccessibility.isReduceMotionEnabled, tablet: scene.traitCollection.userInterfaceIdiom == .pad, zone: Int32(TimeZone.current.secondsFromGMT()), screen: screen))
        Start.mark("start handled", log: log)
        Start.firstFrame(log: log)
        core.phone.watch()
        for context in connectionOptions.urlContexts { core.send(.url(url: context.url.absoluteString)) }
        if let link = connectionOptions.userActivities.first?.webpageURL { core.send(.url(url: link.absoluteString)) }
    }

    func scene(_ scene: UIScene, openURLContexts URLContexts: Set<UIOpenURLContext>) {
        for context in URLContexts { AppDelegate.core?.send(.url(url: context.url.absoluteString)) }
    }

    func scene(_ scene: UIScene, continue userActivity: NSUserActivity) {
        guard let link = userActivity.webpageURL else { return }
        AppDelegate.core?.send(.url(url: link.absoluteString))
    }
}

@MainActor enum Alone {
    private static var vouy: Vouy?
    private static var bridge: Bridge?
    private static var leaving = false

    static func send(_ event: Event) {
        guard let vouy = start() else { return }
        run(vouy.event(event: event))
    }

    static func leave() {
        if Notes.shared.busy { leaving = true } else { stop() }
    }

    static func settle() {
        if leaving { stop() }
    }

    private static func start() -> Vouy? {
        if let vouy { return vouy }
        guard !leaving, AppDelegate.core == nil else { return nil }
        let files = FileManager.default
        let dir = files.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("vouy")
        let cache = files.urls(for: .cachesDirectory, in: .userDomainMask)[0].appendingPathComponent("vouy")
        try? files.createDirectory(at: dir, withIntermediateDirectories: true)
        try? files.createDirectory(at: cache, withIntermediateDirectories: true)
        let bridge = Bridge()
        guard let made = try? Vouy(host: bridge, dir: dir.path, cache: cache.path, device: UIDevice.current.name) else { return nil }
        bridge.onWake = {
            if let vouy = Alone.vouy { Alone.run(vouy.event(event: .woke)) }
        }
        vouy = made
        self.bridge = bridge
        run(made.event(event: .back))
        return made
    }

    private static func run(_ cmds: [Cmd]) {
        for cmd in cmds {
            switch cmd {
            case .notify(let id, let title, let body, let thread, let actions): Notes.shared.notify(id: id, title: title, body: body, thread: thread, actions: actions)
            case .unnotify(let id): Notes.shared.forget(id)
            default: break
            }
        }
    }

    private static func stop() {
        bridge?.onWake = nil
        vouy = nil
        bridge = nil
        leaving = false
    }
}
