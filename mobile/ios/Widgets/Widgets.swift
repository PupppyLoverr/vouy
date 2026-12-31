import SwiftUI
import WidgetKit

@main
struct VouyWidgets: WidgetBundle {
    var body: some Widget {
        TasksWidget()
    }
}

struct TasksWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "tasks", provider: Feed()) { entry in
            Text(entry.board.need.first?.title ?? "Vouy")
                .containerBackground(Color.black, for: .widget)
        }
        .configurationDisplayName("Tasks")
        .description("What needs you and what is running.")
    }
}

struct Entry: TimelineEntry {
    var date: Date
    var board: Board
}

struct Feed: TimelineProvider {
    func placeholder(in context: Context) -> Entry { Entry(date: .now, board: Board()) }
    func getSnapshot(in context: Context, completion: @escaping (Entry) -> Void) { completion(Entry(date: .now, board: Board.load() ?? Board())) }
    func getTimeline(in context: Context, completion: @escaping (Timeline<Entry>) -> Void) {
        completion(Timeline(entries: [Entry(date: .now, board: Board.load() ?? Board())], policy: .never))
    }
}
