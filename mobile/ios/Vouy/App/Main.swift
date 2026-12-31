import UIKit
import os

@main
final class AppDelegate: UIResponder, UIApplicationDelegate {
    var window: UIWindow?
    var core: Core?
    let log = Logger(subsystem: "uy.vo.mobile", category: "start")

    func application(_ application: UIApplication, didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        let born = Start.processAge()
        let window = UIWindow(frame: UIScreen.main.bounds)
        self.window = window
        do {
            core = try Core(window: window)
        } catch {
            log.error("core failed: \(error.localizedDescription, privacy: .public)")
            return false
        }
        window.makeKeyAndVisible()
        guard let core else { return false }
        let room = core.stage.room()
        let screen = UserDefaults.standard.string(forKey: "screen")
        core.send(.start(room: room, dark: window.traitCollection.userInterfaceStyle != .light, still: UIAccessibility.isReduceMotionEnabled, tablet: UIDevice.current.userInterfaceIdiom == .pad, zone: Int32(TimeZone.current.secondsFromGMT()), screen: screen))
        Start.firstFrame(after: born, log: log)
        core.phone.watch()
        return true
    }

    func application(_ app: UIApplication, open url: URL, options: [UIApplication.OpenURLOptionsKey: Any] = [:]) -> Bool {
        core?.send(.url(url: url.absoluteString))
        return true
    }

    func application(_ application: UIApplication, continue userActivity: NSUserActivity, restorationHandler: @escaping ([any UIUserActivityRestoring]?) -> Void) -> Bool {
        guard let url = userActivity.webpageURL else { return false }
        core?.send(.url(url: url.absoluteString))
        return true
    }

    func application(_ application: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken deviceToken: Data) {
        let token = deviceToken.map { String(format: "%02x", $0) }.joined()
        #if DEBUG
        core?.send(.token(token: token, sandbox: true))
        #else
        core?.send(.token(token: token, sandbox: false))
        #endif
    }
}
