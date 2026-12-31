import SwiftUI
import WidgetKit

extension Board {
    static let sample = Board(
        need: [Row(id: "a", title: "Release 0.4.2", mood: "need", right: "Review"), Row(id: "b", title: "Pricing pages", mood: "need", right: "Review")],
        rows: [
            Row(id: "a", title: "Release 0.4.2", mood: "need", right: "Review"),
            Row(id: "c", title: "Save button", mood: "work", right: "1:24"),
            Row(id: "d", title: "Fix the login redirect", mood: "done", right: "3 files"),
        ],
        mate: Mate(name: "Scout", picture: "", line: "Searching support mail", tint: "3a210e")
    )

    static func link(_ text: String, or fallback: String) -> URL {
        URL(string: text.isEmpty ? fallback : text) ?? URL(fileURLWithPath: "/")
    }
}

struct NeedsView: View {
    var board: Board

    var body: some View {
        let count = board.need.count
        VStack(alignment: .leading, spacing: 0) {
            Eyes(mood: count > 0 ? "need" : "idle").frame(width: 40, height: 16)
            Spacer(minLength: 0)
            Text(count > 0 ? "\(count) need you" : "All clear")
                .font(Ink.font(17, .semibold)).tracking(-0.17).lineLimit(1)
                .frame(height: 22)
            Text(lines)
                .font(Ink.font(14)).tracking(-0.14).foregroundStyle(Ink.muted)
                .lineSpacing(2).lineLimit(2)
        }
        .foregroundStyle(.white)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
        .padding(18)
    }

    private var lines: String {
        if board.need.isEmpty {
            let running = board.busy
            return running == 0 ? "Nothing running" : running == 1 ? "1 task running" : "\(running) tasks running"
        }
        return board.need.prefix(2).map(\.title).joined(separator: "\n")
    }
}

struct MateView: View {
    var mate: Board.Mate?

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Circle()
                .fill(Ink.hex(mate?.tint ?? "") ?? Color.white.opacity(0.13))
                .overlay { picture.resizable().scaledToFill() }
                .clipShape(Circle())
                .frame(width: 46, height: 46)
            Spacer(minLength: 0)
            Text(mate?.name ?? "Crew")
                .font(Ink.font(17, .semibold)).tracking(-0.17).lineLimit(1)
                .frame(height: 22)
            Text(mate?.line ?? "Nobody is working")
                .font(Ink.font(14)).tracking(-0.14).foregroundStyle(Ink.muted)
                .lineSpacing(2).lineLimit(2)
        }
        .foregroundStyle(.white)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
        .padding(EdgeInsets(top: 16, leading: 18, bottom: 18, trailing: 18))
    }

    private var picture: Image {
        guard let name = mate?.picture, !name.isEmpty, let dir = Board.url()?.deletingLastPathComponent(),
              let image = UIImage(contentsOfFile: dir.appendingPathComponent(name).path) else { return Image(uiImage: UIImage()) }
        return Image(uiImage: image)
    }
}

struct TasksView: View {
    var rows: [Board.Row]

    var body: some View {
        let shown = Array(rows.prefix(3))
        VStack(spacing: 0) {
            if shown.isEmpty {
                HStack(spacing: 13) {
                    Eyes(mood: "idle").frame(width: 30, height: 12)
                    Text("No tasks yet").font(Ink.font(16, .medium)).tracking(-0.16)
                    Spacer(minLength: 0)
                }
                .frame(height: 48)
                .padding(.horizontal, 18)
                Spacer(minLength: 0)
            }
            ForEach(Array(shown.enumerated()), id: \.offset) { n, row in
                Link(destination: Board.link(row.link, or: "vouy://task/\(row.id)")) {
                    VStack(spacing: 0) {
                        HStack(spacing: 13) {
                            Eyes(mood: row.mood).frame(width: 30, height: 12)
                            Text(row.title).font(Ink.font(16, .medium)).tracking(-0.16).lineLimit(1).truncationMode(.tail)
                                .frame(maxWidth: .infinity, alignment: .leading)
                            side(row).font(Ink.font(15)).tracking(-0.15).foregroundStyle(Ink.muted).lineLimit(1)
                        }
                        .frame(height: 48)
                        if n < shown.count - 1 { Rectangle().fill(Ink.line).frame(height: 1) }
                    }
                    .padding(.horizontal, 18)
                }
            }
            if !shown.isEmpty { Spacer(minLength: 0) }
        }
        .foregroundStyle(.white)
        .padding(.vertical, 7)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
    }

    @ViewBuilder private func side(_ row: Board.Row) -> some View {
        if row.right.isEmpty, row.since > 0 {
            Text(timerInterval: Date(timeIntervalSince1970: row.since)...Date.distantFuture, countsDown: false)
                .monospacedDigit().multilineTextAlignment(.trailing).frame(maxWidth: 72, alignment: .trailing)
        } else {
            Text(row.right)
        }
    }
}

struct TellView: View {
    @Environment(\.widgetFamily) var family
    var board: Board

    var body: some View {
        switch family {
        case .accessoryCircular:
            ZStack {
                AccessoryWidgetBackground()
                VStack(spacing: 2) {
                    Eyes(mood: board.need.isEmpty ? "work" : "need", color: .white).frame(width: 30, height: 12)
                    if !board.need.isEmpty { Text("\(board.need.count)").font(Ink.font(15, .semibold)) }
                }
            }
            .widgetURL(Board.link("", or: board.need.isEmpty ? "vouy://new" : "vouy://needs"))
        case .accessoryInline:
            Text(board.need.isEmpty ? "Tell Vouy" : "\(board.need.count) need you")
                .widgetURL(Board.link("", or: board.need.isEmpty ? "vouy://new" : "vouy://needs"))
        default:
            HStack(spacing: 10) {
                Eyes(mood: "work", color: .white).frame(width: 28, height: 10)
                Link(destination: Board.link("", or: "vouy://new")) {
                    Text("Tell Vouy").font(Ink.font(16)).frame(maxWidth: .infinity, alignment: .leading)
                }
                Link(destination: Board.link("", or: "vouy://voice")) {
                    Mic().stroke(style: StrokeStyle(lineWidth: 1.6, lineCap: .round, lineJoin: .round)).frame(width: 20, height: 20)
                }
            }
            .padding(.horizontal, 12)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(AccessoryWidgetBackground().clipShape(Capsule()))
            .widgetURL(Board.link("", or: "vouy://new"))
        }
    }
}

struct LiveCard: View {
    var state: TaskActivity.ContentState

    var body: some View {
        VStack(spacing: 12) {
            HStack(spacing: 12) {
                if state.eyes != "" {
                    Eyes(mood: state.mood, color: state.eyes.flatMap(Ink.hex) ?? .white).frame(width: 36, height: 14).frame(width: 40, height: 40)
                }
                VStack(alignment: .leading, spacing: 0) {
                    Text(state.title).font(Ink.font(16, .semibold)).tracking(-0.16).lineLimit(1).frame(height: 21)
                    Text(state.line).font(Ink.font(15)).tracking(-0.15).lineLimit(1).frame(height: 20)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                Clock(state: state).font(Ink.font(17, .semibold))
            }
            if state.steps > 0 { Steps(state: state) }
        }
        .foregroundStyle(.white)
        .padding(EdgeInsets(top: 14, leading: 16, bottom: 14, trailing: 16))
    }
}

struct Clock: View {
    var state: TaskActivity.ContentState

    var body: some View {
        let start = Date(timeIntervalSince1970: state.started > 0 ? state.started : Date().timeIntervalSince1970)
        Group {
            if state.ended < 0 {
                EmptyView()
            } else if state.ended > 0 {
                Text(Duration.seconds(max(0, state.ended - state.started)).formatted(.time(pattern: .minuteSecond)))
            } else {
                Text(timerInterval: start...Date.distantFuture, countsDown: false)
            }
        }
        .monospacedDigit()
        .multilineTextAlignment(.trailing)
        .fixedSize()
    }
}

struct Steps: View {
    var state: TaskActivity.ContentState

    var body: some View {
        HStack(spacing: 5) {
            ForEach(0..<min(max(state.steps, 0), 12), id: \.self) { n in
                Capsule().fill(Color.white.opacity(n < state.step ? 1 : 0.3))
                    .overlay(alignment: .leading) {
                        if n == state.step {
                            GeometryReader { box in
                                Capsule().fill(Color.white).frame(width: box.size.width * min(max(state.part, 0), 1))
                            }
                        }
                    }
                    .frame(height: 5)
            }
        }
    }
}
