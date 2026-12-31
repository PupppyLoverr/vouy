import XCTest

final class SealTests: XCTestCase {
    private let epk = "B6r/Pp/BZydVRPTDpqF82Dfy7G54zYpXsePfs8wDWnY="
    private let nonce = "AwMDAwMDAwMDAwMD"
    private let box = "WSnP0HkBZhGo72Xneh7tjhDyqP1kRw1I2yKZHgfH8JD0TTIrZscpirjqMWDMynRWqsDDnKEPRKZ47ampVZWRpefkmGqolVyERrDw830="

    func testOpensWhatTheServerSealed() {
        let note = Seal.open(epk: epk, nonce: nonce, box: box, with: Data(repeating: 7, count: 32))
        XCTAssertEqual(note?["ask"] as? String, "hub-17")
        XCTAssertNil(Seal.open(epk: epk, nonce: nonce, box: box, with: Data(repeating: 8, count: 32)))
    }

    func testReadsBothKindsOfProgress() throws {
        let read = { (text: String) in try JSONDecoder().decode(TaskActivity.ContentState.self, from: Data(text.utf8)) }
        let sealed = try read(#"{"v":1,"epk":"\#(epk)","n":"\#(nonce)","box":"\#(box)"}"#)
        XCTAssertEqual(sealed.box, box)
        XCTAssertEqual(sealed.shown.title, "Vouy")
        let plain = TaskActivity.ContentState(title: "Save button", line: "Editing card.rs", steps: 3, step: 1, started: 5)
        let back = try JSONDecoder().decode(TaskActivity.ContentState.self, from: JSONEncoder().encode(plain))
        XCTAssertEqual(back, plain)
        XCTAssertEqual(back.shown, plain)
    }

    func testBoardHearsNews() {
        var board = Board(need: [], rows: [.init(id: "o/a", title: "Save button", mood: "work", since: 5)], busy: 1)
        board.heard(id: "o/a", kind: "ask", title: "Save button needs you")
        XCTAssertEqual(board.need.map(\.title), ["Save button"])
        XCTAssertEqual(board.busy, 0)
        board.heard(id: "o/a", kind: "done", title: "Save button is done")
        XCTAssertTrue(board.need.isEmpty)
        XCTAssertEqual(board.rows.first?.right, "Done")
    }
}
