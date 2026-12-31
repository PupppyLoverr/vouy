import SwiftUI
import WidgetKit

@main
struct VouyWidgets: WidgetBundle {
    var body: some Widget {
        NeedsWidget()
        MateWidget()
        TasksWidget()
        TellWidget()
        TaskLive()
        TalkControl()
        PhotoControl()
    }
}

struct Entry: TimelineEntry {
    var date: Date
    var board: Board
}

struct Feed: TimelineProvider {
    func placeholder(in context: Context) -> Entry {
        Entry(date: .now, board: .sample)
    }

    func getSnapshot(in context: Context, completion: @escaping (Entry) -> Void) {
        completion(Entry(date: .now, board: context.isPreview ? (Board.load() ?? .sample) : (Board.load() ?? Board())))
    }

    func getTimeline(in context: Context, completion: @escaping (Timeline<Entry>) -> Void) {
        let entry = Entry(date: .now, board: Board.load() ?? Board())
        completion(Timeline(entries: [entry], policy: .after(.now.addingTimeInterval(30 * 60))))
    }
}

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

struct NeedsWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "needs", provider: Feed()) { entry in
            NeedsView(board: entry.board)
                .containerBackground(Ink.card, for: .widget)
                .widgetURL(Board.link("", or: "vouy://needs"))
        }
        .configurationDisplayName("Needs you")
        .description("Tasks that are waiting for your answer.")
        .supportedFamilies([.systemSmall])
        .contentMarginsDisabled()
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
            let running = board.rows.filter { $0.mood == "work" }.count
            return running == 0 ? "Nothing running" : running == 1 ? "1 task running" : "\(running) tasks running"
        }
        return board.need.prefix(2).map(\.title).joined(separator: "\n")
    }
}

struct MateWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "mate", provider: Feed()) { entry in
            MateView(mate: entry.board.mate)
                .containerBackground(Ink.card, for: .widget)
                .widgetURL(Board.link(entry.board.mate?.link ?? "", or: "vouy://crew"))
        }
        .configurationDisplayName("Crew")
        .description("What your crew mate is doing.")
        .supportedFamilies([.systemSmall])
        .contentMarginsDisabled()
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

struct TasksWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "tasks", provider: Feed()) { entry in
            TasksView(rows: entry.board.rows)
                .containerBackground(Ink.card, for: .widget)
                .widgetURL(Board.link("", or: "vouy://tasks"))
        }
        .configurationDisplayName("Tasks")
        .description("Your latest tasks and how they are going.")
        .supportedFamilies([.systemMedium])
        .contentMarginsDisabled()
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
                    HStack(spacing: 13) {
                        Eyes(mood: row.mood).frame(width: 30, height: 12)
                        Text(row.title).font(Ink.font(16, .medium)).tracking(-0.16).lineLimit(1).truncationMode(.tail)
                            .frame(maxWidth: .infinity, alignment: .leading)
                        Text(row.right).font(Ink.font(15)).tracking(-0.15).foregroundStyle(Ink.muted).lineLimit(1)
                    }
                    .frame(height: 48)
                    .overlay(alignment: .bottom) {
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
}

struct TellWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "tell", provider: Feed()) { entry in
            TellView(board: entry.board)
                .containerBackground(.clear, for: .widget)
        }
        .configurationDisplayName("Tell Vouy")
        .description("Start a task from the Lock Screen.")
        .supportedFamilies([.accessoryRectangular, .accessoryCircular, .accessoryInline])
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
        }
    }
}
