import XCTest

@MainActor func settled(_ most: Int = 8) -> XCUIScreenshot {
    var last = XCUIScreen.main.screenshot()
    var same = 0
    for _ in 0..<most {
        Thread.sleep(forTimeInterval: 0.4)
        let next = XCUIScreen.main.screenshot()
        same = next.pngRepresentation == last.pngRepresentation ? same + 1 : 0
        last = next
        if same == 2 { break }
    }
    return last
}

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
            if ["XBrowser"].contains(name) {
                _ = app.webViews.staticTexts.firstMatch.waitForExistence(timeout: 40)
                Thread.sleep(forTimeInterval: 2)
            }
            let allow = XCUIApplication(bundleIdentifier: "com.apple.springboard").alerts.buttons["Allow"]
            if allow.exists {
                allow.tap()
                Thread.sleep(forTimeInterval: 0.6)
            }
            var tries = 0
            while tries < 20, app.descendants(matching: .any)["Loading"].firstMatch.exists {
                Thread.sleep(forTimeInterval: 0.5)
                tries += 1
            }
            let shot = settled()
            let keep = XCTAttachment(screenshot: shot)
            keep.name = name
            keep.lifetime = .keepAlways
            add(keep)
            if let out { try? shot.pngRepresentation.write(to: out.appendingPathComponent("\(name).png")) }
            app.terminate()
        }
    }
}
