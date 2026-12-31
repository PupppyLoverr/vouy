import XCTest

final class TabletShots: XCTestCase {
    @MainActor func testTablet() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .pad, "iPad only")
        let out = ProcessInfo.processInfo.environment["SHOTS"].map { URL(fileURLWithPath: $0) }
        let turns: [(UIDeviceOrientation, String, [String])] = [
            (.landscapeLeft, "T", ["XTablet", "XHome", "XTasks", "XCrew", "XBoard", "XSettings", "XWrite"]),
            (.portrait, "U", ["XTablet", "XHome", "XVoice"]),
        ]
        for (turn, mark, names) in turns {
            XCUIDevice.shared.orientation = turn
            for name in names {
                let app = XCUIApplication()
                app.launchArguments = ["-screen", name]
                app.launch()
                Thread.sleep(forTimeInterval: 2.5)
                let shot = XCUIScreen.main.screenshot()
                let keep = XCTAttachment(screenshot: shot)
                keep.name = "\(mark)-\(name)"
                keep.lifetime = .keepAlways
                add(keep)
                if let out { try? shot.pngRepresentation.write(to: out.appendingPathComponent("\(mark)-\(name).png")) }
                app.terminate()
            }
        }
        XCUIDevice.shared.orientation = .portrait
    }
}
