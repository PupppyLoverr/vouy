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
}
