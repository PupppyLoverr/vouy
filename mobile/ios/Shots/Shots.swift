import XCTest

final class Shots: XCTestCase {
    @MainActor func testScreens() throws {
        let names = (ProcessInfo.processInfo.environment["SCREENS"] ?? "XHome").split(separator: ",").map(String.init)
        let out = ProcessInfo.processInfo.environment["SHOTS"].map { URL(fileURLWithPath: $0) }
        if let out { try? FileManager.default.createDirectory(at: out, withIntermediateDirectories: true) }
        for name in names {
            let app = XCUIApplication()
            app.launchArguments = ["-screen", name]
            app.launch()
            Thread.sleep(forTimeInterval: 1.2)
            let shot = XCUIScreen.main.screenshot()
            let keep = XCTAttachment(screenshot: shot)
            keep.name = name
            keep.lifetime = .keepAlways
            add(keep)
            if let out { try? shot.pngRepresentation.write(to: out.appendingPathComponent("\(name).png")) }
            app.terminate()
        }
    }
}
