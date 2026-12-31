import ActivityKit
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

struct TaskLive: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: TaskActivity.self) { context in
            LiveCard(state: context.state.shown)
                .activityBackgroundTint(Color(red: 60 / 255, green: 60 / 255, blue: 70 / 255).opacity(0.34))
                .activitySystemActionForegroundColor(.white)
                .widgetURL(Board.link(context.attributes.link, or: "vouy://task/\(context.attributes.task)"))
        } dynamicIsland: { context in
            let state = context.state.shown
            return DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    Eyes(mood: state.mood).frame(width: 36, height: 14).padding(.leading, 6).frame(maxHeight: .infinity)
                }
                DynamicIslandExpandedRegion(.trailing) {
                    Clock(state: state).font(Ink.font(17, .semibold)).padding(.trailing, 6).frame(maxHeight: .infinity)
                }
                DynamicIslandExpandedRegion(.center) {
                    Text(state.title).font(Ink.font(16, .semibold)).lineLimit(1)
                }
                DynamicIslandExpandedRegion(.bottom) {
                    VStack(alignment: .leading, spacing: 10) {
                        Text(state.line).font(Ink.font(15)).foregroundStyle(Ink.muted).lineLimit(1)
                        if state.steps > 0 { Steps(state: state) }
                    }
                    .padding(.horizontal, 6)
                }
            } compactLeading: {
                Eyes(mood: state.mood).frame(width: 22, height: 9)
            } compactTrailing: {
                Clock(state: state).font(Ink.font(14, .semibold)).frame(maxWidth: 44)
            } minimal: {
                Eyes(mood: state.mood).frame(width: 20, height: 8)
            }
            .widgetURL(Board.link(context.attributes.link, or: "vouy://task/\(context.attributes.task)"))
            .keylineTint(Ink.mood(state.mood))
        }
    }
}
