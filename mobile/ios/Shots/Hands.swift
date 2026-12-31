import XCTest

@MainActor private enum Rush {
    static let on: Bool = {
        guard let type = NSClassFromString("XCUIApplicationProcess") else { return false }
        let skip: @convention(block) (AnyObject, Bool) -> Void = { _, _ in }
        let skipEvent: @convention(block) (AnyObject, Bool, Bool) -> Void = { _, _, _ in }
        var found = false
        if let m = class_getInstanceMethod(type, NSSelectorFromString("waitForQuiescenceIncludingAnimationsIdle:")) {
            method_setImplementation(m, imp_implementationWithBlock(skip))
            found = true
        }
        if let m = class_getInstanceMethod(type, NSSelectorFromString("waitForQuiescenceIncludingAnimationsIdle:isPreEvent:")) {
            method_setImplementation(m, imp_implementationWithBlock(skipEvent))
            found = true
        }
        return found
    }()
}

class Touching: XCTestCase {
    @MainActor func open(_ name: String) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["-screen", name]
        if !Rush.on { print("the tests wait for every animation") }
        app.launch()
        return app
    }

    @MainActor func thing(_ app: XCUIApplication, _ words: String) -> XCUIElement {
        let found = app.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH %@", words)).firstMatch
        XCTAssertTrue(found.waitForExistence(timeout: 30), "nothing says \(words)")
        return found
    }

    @MainActor func still(_ found: XCUIElement) {
        var last = found.frame
        for _ in 0..<20 {
            Thread.sleep(forTimeInterval: 0.15)
            let next = found.frame
            if next == last { return }
            last = next
        }
    }

    @MainActor func touch(_ app: XCUIApplication, _ words: String) {
        let found = thing(app, words)
        still(found)
        found.tap()
    }

    @MainActor func press(_ app: XCUIApplication, _ name: String) {
        let found = app.buttons[name].firstMatch
        XCTAssertTrue(found.waitForExistence(timeout: 30), "no button \(name)")
        still(found)
        found.tap()
    }

    @MainActor func box(_ app: XCUIApplication, _ words: String) -> XCUIElement {
        let named = NSPredicate(format: "label == %@", words)
        let area = app.textViews.matching(named).firstMatch
        let line = app.textFields.matching(named).firstMatch
        for _ in 0..<40 {
            if area.exists { return area }
            if line.exists { return line }
            Thread.sleep(forTimeInterval: 0.5)
        }
        XCTFail("no text box called \(words)")
        return area
    }

    @MainActor func write(_ app: XCUIApplication, _ box: XCUIElement, _ words: String, _ line: UInt = #line) {
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 20), "no keyboard for \(words)", line: line)
        for letter in words.prefix(4) { box.typeText(String(letter)) }
        box.typeText(String(words.dropFirst(4)))
        var got = ""
        for _ in 0..<20 {
            got = box.value as? String ?? ""
            if got.lowercased().contains(words) { break }
            Thread.sleep(forTimeInterval: 0.25)
        }
        XCTAssertTrue(got.lowercased().contains(words), "typed \(words), the box says \(got)", line: line)
        XCTAssertTrue(app.keyboards.firstMatch.exists, "the keyboard closed after \(words)", line: line)
    }

    @MainActor func keep(_ name: String) {
        let shot = settled()
        let kept = XCTAttachment(screenshot: shot)
        kept.name = name
        kept.lifetime = .keepAlways
        add(kept)
        guard let dir = ProcessInfo.processInfo.environment["SHOTS"] else { return }
        try? FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
        try? shot.pngRepresentation.write(to: URL(fileURLWithPath: dir).appendingPathComponent("\(name).png"))
    }
}

final class Hands: Touching {
    @MainActor func testPicksWhoThenWrites() {
        let app = open("XWho")
        let scout = thing(app, "Scout")
        keep("H-Who")
        still(scout)
        scout.tap()
        write(app, box(app, "Write a message"), "hello there")
        keep("H-WhoTyped")
    }

    @MainActor func testWritesInASearchBox() {
        let app = open("XSkills")
        let search = box(app, "Search skills")
        still(search)
        search.tap()
        write(app, search, "review")
        keep("H-Skills")
    }

    @MainActor func testChangesAName() {
        let app = open("XNewMate")
        let name = box(app, "Name")
        still(name)
        name.tap()
        write(app, name, "abcdef")
        keep("H-Name")
    }

    @MainActor func testAnswersATask() {
        let app = open("XTask")
        touch(app, "Tell Vouy more")
        write(app, box(app, "Tell Vouy more"), "do the rest too")
        keep("H-TaskTyped")
        press(app, "Send")
        _ = thing(app, "do the rest too")
        keep("H-TaskSent")
    }

    @MainActor func testPutsTheKeyboardAway() {
        let app = open("XTask")
        touch(app, "Tell Vouy more")
        let words = box(app, "Tell Vouy more")
        write(app, words, "first")
        touch(app, "Done. The button shrinks")
        XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 10), "a tap on the chat puts the keyboard away")
        keep("H-Away")
        still(words)
        words.tap()
        write(app, words, " then")
        let from = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.3))
        from.press(forDuration: 0.05, thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.97)))
        XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 10), "a drag puts the keyboard away")
        keep("H-Dragged")
    }

    @MainActor func testWritesToTheCrew() {
        let app = open("XCrewChat")
        touch(app, "Message everyone")
        write(app, box(app, "Message everyone"), "looks good to me")
        press(app, "Send")
        _ = thing(app, "looks good to me")
        keep("H-CrewSent")
    }

    @MainActor func testComesBackToTheWords() {
        let app = open("XWriteNew")
        let words = box(app, "Tell Vouy")
        write(app, words, "first part")
        press(app, "Add")
        _ = thing(app, "Plan first")
        keep("H-Add")
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.12)).tap()
        write(app, box(app, "Tell Vouy"), " and second")
        keep("H-AddBack")
    }

    @MainActor func testSearchesTasks() {
        let app = open("XSearch")
        write(app, box(app, "Search"), " redirect")
        _ = thing(app, "Fix the login redirect")
        keep("H-Search")
    }
}
