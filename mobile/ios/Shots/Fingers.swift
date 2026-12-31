import XCTest

final class Fingers: Touching {
    @MainActor func shows(_ app: XCUIApplication, _ words: String, _ line: UInt = #line) {
        let found = app.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH %@", words)).firstMatch
        XCTAssertTrue(found.waitForExistence(timeout: 20), "nothing says \(words)", line: line)
    }

    @MainActor func hides(_ app: XCUIApplication, _ words: String, _ line: UInt = #line) {
        let found = app.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH %@", words)).firstMatch
        XCTAssertTrue(found.waitForNonExistence(timeout: 20), "\(words) is still there", line: line)
    }

    @MainActor func at(_ app: XCUIApplication, _ x: CGFloat, _ y: CGFloat) -> XCUICoordinate {
        app.coordinate(withNormalizedOffset: CGVector(dx: x, dy: y))
    }

    @MainActor func testWalksTheTabs() {
        let app = open("XHome")
        press(app, "Home")
        for _ in 0..<3 {
            app.buttons["Tasks"].firstMatch.tap()
            app.buttons["Crew"].firstMatch.tap()
            app.buttons["Home"].firstMatch.tap()
        }
        shows(app, "Good morning")
        press(app, "Tasks")
        shows(app, "Done, Fix the login redirect")
        press(app, "Crew")
        shows(app, "Everyone, Critic")
        press(app, "Home")
        shows(app, "Good morning")
        keep("H-Tabs")
    }

    @MainActor func testOpensATaskAndSwipesBack() {
        let app = open("XTasks")
        touch(app, "Done, Fix the login redirect")
        shows(app, "Back")
        Thread.sleep(forTimeInterval: 1)
        at(app, 0.001, 0.45).press(forDuration: 0.05, thenDragTo: at(app, 0.2, 0.45), withVelocity: .slow, thenHoldForDuration: 0.4)
        Thread.sleep(forTimeInterval: 1)
        shows(app, "Back")
        hides(app, "Start a task")
        at(app, 0.001, 0.45).press(forDuration: 0.05, thenDragTo: at(app, 0.9, 0.45))
        shows(app, "Start a task")
        touch(app, "Done, Fix the login redirect")
        touch(app, "Back")
        shows(app, "Start a task")
        keep("H-Back")
    }

    @MainActor func testTapsTwiceOpensOnce() {
        let app = open("XTasks")
        let row = thing(app, "Done, Fix the login redirect")
        still(row)
        row.doubleTap()
        shows(app, "Back")
        Thread.sleep(forTimeInterval: 1)
        touch(app, "Back")
        shows(app, "Start a task")
    }

    @MainActor func testSwipesARow() {
        let app = open("XTasks")
        let row = thing(app, "Done, Fix the login redirect")
        still(row)
        row.swipeLeft()
        let archive = thing(app, "Archive")
        still(archive)
        keep("H-Row")
        archive.tap()
        hides(app, "Done, Fix the login redirect")
        keep("H-Archived")
    }

    @MainActor func testDragsASheet() {
        let app = open("XTaskMenu")
        let rename = thing(app, "Rename")
        still(rename)
        let from = rename.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        from.press(forDuration: 0.05, thenDragTo: from.withOffset(CGVector(dx: 0, dy: 60)), withVelocity: .slow, thenHoldForDuration: 0.4)
        XCTAssertTrue(rename.exists, "a small drag leaves the sheet open")
        keep("H-SheetStays")
        from.press(forDuration: 0.05, thenDragTo: at(app, 0.5, 0.98))
        hides(app, "Rename")
        shows(app, "Tell Vouy more")
        keep("H-SheetGone")
    }

    @MainActor func testScrollsAndComesBack() {
        let app = open("XSettings")
        shows(app, "Close")
        Thread.sleep(forTimeInterval: 1)
        app.swipeUp()
        app.swipeDown()
        touch(app, "Servers")
        shows(app, "Back")
        keep("H-Servers")
        touch(app, "Back")
        shows(app, "Privacy and security")
        app.swipeUp()
        touch(app, "About")
        shows(app, "Back")
        touch(app, "Back")
        shows(app, "Close")
        touch(app, "Close")
        hides(app, "Close")
    }

    @MainActor func testAnswersFromTheInbox() {
        let app = open("XNeeds")
        let allow = thing(app, "Allow")
        still(allow)
        allow.tap()
        hides(app, "Allow")
        keep("H-Allowed")
    }

    @MainActor func testPullsToRefresh() {
        let app = open("XTasks")
        still(thing(app, "Done, Fix the login redirect"))
        at(app, 0.5, 0.35).press(forDuration: 0.05, thenDragTo: at(app, 0.5, 0.85))
        shows(app, "Done, Fix the login redirect")
        touch(app, "Done, Fix the login redirect")
        shows(app, "Back")
    }
}
