import XCTest

final class Hands: XCTestCase {
    @MainActor private func open(_ name: String) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["-screen", name]
        app.launch()
        return app
    }

    @MainActor private func thing(_ app: XCUIApplication, _ words: String) -> XCUIElement {
        let found = app.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH %@", words)).firstMatch
        XCTAssertTrue(found.waitForExistence(timeout: 30), "nothing says \(words)")
        return found
    }

    @MainActor private func box(_ app: XCUIApplication, _ words: String) -> XCUIElement {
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

    @MainActor private func write(_ app: XCUIApplication, _ box: XCUIElement, _ words: String, _ line: UInt = #line) {
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 20), "no keyboard for \(words)", line: line)
        for letter in words.prefix(4) { box.typeText(String(letter)) }
        box.typeText(String(words.dropFirst(4)))
        let got = box.value as? String ?? ""
        XCTAssertTrue(got.lowercased().contains(words), "typed \(words), the box says \(got)", line: line)
        XCTAssertTrue(app.keyboards.firstMatch.exists, "the keyboard closed after \(words)", line: line)
    }

    @MainActor private func keep(_ name: String) {
        let shot = settled()
        let kept = XCTAttachment(screenshot: shot)
        kept.name = name
        kept.lifetime = .keepAlways
        add(kept)
        guard let dir = ProcessInfo.processInfo.environment["SHOTS"] else { return }
        try? FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
        try? shot.pngRepresentation.write(to: URL(fileURLWithPath: dir).appendingPathComponent("\(name).png"))
    }

    @MainActor func testPicksWhoThenWrites() {
        let app = open("XWho")
        let scout = thing(app, "Scout")
        keep("H-Who")
        scout.tap()
        write(app, box(app, "Write a message"), "hello there")
        keep("H-WhoTyped")
    }

    @MainActor func testWritesInASearchBox() {
        let app = open("XSkills")
        let search = box(app, "Search skills")
        search.tap()
        write(app, search, "review")
        keep("H-Skills")
    }

    @MainActor func testChangesAName() {
        let app = open("XNewMate")
        let name = box(app, "Name")
        name.tap()
        write(app, name, "abcdef")
        keep("H-Name")
    }

    @MainActor func testAnswersATask() {
        let app = open("XTask")
        thing(app, "Tell Vouy more").tap()
        write(app, box(app, "Tell Vouy more"), "do the rest too")
        keep("H-TaskTyped")
        app.buttons["Send"].firstMatch.tap()
        _ = thing(app, "do the rest too")
        keep("H-TaskSent")
    }

    @MainActor func testPutsTheKeyboardAway() {
        let app = open("XTask")
        thing(app, "Tell Vouy more").tap()
        let words = box(app, "Tell Vouy more")
        write(app, words, "first")
        thing(app, "Done. The button shrinks").tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 10), "a tap on the chat puts the keyboard away")
        keep("H-Away")
        words.tap()
        write(app, words, " then")
        let from = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.3))
        from.press(forDuration: 0.05, thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.97)))
        XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 10), "a drag puts the keyboard away")
        keep("H-Dragged")
    }

    @MainActor func testWritesToTheCrew() {
        let app = open("XCrewChat")
        thing(app, "Message everyone").tap()
        write(app, box(app, "Message everyone"), "looks good to me")
        app.buttons["Send"].firstMatch.tap()
        _ = thing(app, "looks good to me")
        keep("H-CrewSent")
    }

    @MainActor func testComesBackToTheWords() {
        let app = open("XWriteNew")
        let words = box(app, "Tell Vouy")
        write(app, words, "first part")
        app.buttons["Add"].firstMatch.tap()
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
