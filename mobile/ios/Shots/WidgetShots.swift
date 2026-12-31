import CoreText
import SwiftUI
import XCTest

final class WidgetShots: XCTestCase {
    @MainActor func testWidgets() throws {
        let bundle = Bundle(for: WidgetShots.self)
        for url in bundle.urls(forResourcesWithExtension: "ttf", subdirectory: nil) ?? [] {
            CTFontManagerRegisterFontsForURL(url as CFURL, .process, nil)
        }
        var board = Board.sample
        board.mate?.picture = ""
        let scout = bundle.url(forResource: "crew-scout", withExtension: "webp").flatMap { UIImage(contentsOfFile: $0.path) }
        let live = TaskActivity.ContentState(title: "Save button", line: "Editing card.rs, 2 of 3", mood: "work", steps: 3, step: 1, part: 0.45, started: Date().timeIntervalSince1970 - 84, ended: Date().timeIntervalSince1970)
        let card = RoundedRectangle(cornerRadius: 22, style: .continuous)
        save("W-Needs", NeedsView(board: board).frame(width: 159, height: 159).background(Ink.card).clipShape(card))
        save("W-Mate", MateShot(board: board, picture: scout).frame(width: 159, height: 159).background(Ink.card).clipShape(card))
        save("W-Tasks", TasksView(rows: board.rows).frame(width: 338, height: 158).background(Ink.card).clipShape(card))
        save("W-Live", LiveCard(state: live).frame(width: 366).background(Color(red: 60 / 255, green: 60 / 255, blue: 70 / 255).opacity(0.34)).clipShape(RoundedRectangle(cornerRadius: 28, style: .continuous)))
    }

    @MainActor private func save(_ name: String, _ view: some View) {
        let renderer = ImageRenderer(content: view.environment(\.colorScheme, .dark))
        renderer.scale = 2
        guard let image = renderer.uiImage, let data = image.pngData() else { return XCTFail("no image for \(name)") }
        let keep = XCTAttachment(image: image)
        keep.name = name
        keep.lifetime = .keepAlways
        add(keep)
        if let dir = ProcessInfo.processInfo.environment["SHOTS"] {
            try? data.write(to: URL(fileURLWithPath: dir).appendingPathComponent("\(name).png"))
        }
    }
}

struct MateShot: View {
    var board: Board
    var picture: UIImage?

    var body: some View {
        ZStack(alignment: .topLeading) {
            MateView(mate: board.mate)
            if let picture {
                Image(uiImage: picture).resizable().scaledToFill().frame(width: 46, height: 46).clipShape(Circle()).padding(EdgeInsets(top: 16, leading: 18, bottom: 0, trailing: 0))
            }
        }
    }
}
