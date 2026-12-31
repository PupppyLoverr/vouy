import ActivityKit
import SwiftUI
import WidgetKit

struct TaskLive: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: TaskActivity.self) { context in
            LiveCard(state: context.state)
                .activityBackgroundTint(Color(red: 60 / 255, green: 60 / 255, blue: 70 / 255).opacity(0.34))
                .activitySystemActionForegroundColor(.white)
                .widgetURL(Board.link(context.attributes.link, or: "vouy://task/\(context.attributes.task)"))
        } dynamicIsland: { context in
            DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    Eyes(mood: context.state.mood).frame(width: 36, height: 14).padding(.leading, 6).frame(maxHeight: .infinity)
                }
                DynamicIslandExpandedRegion(.trailing) {
                    Clock(state: context.state).font(Ink.font(17, .semibold)).padding(.trailing, 6).frame(maxHeight: .infinity)
                }
                DynamicIslandExpandedRegion(.center) {
                    Text(context.state.title).font(Ink.font(16, .semibold)).lineLimit(1)
                }
                DynamicIslandExpandedRegion(.bottom) {
                    VStack(alignment: .leading, spacing: 10) {
                        Text(context.state.line).font(Ink.font(15)).foregroundStyle(Ink.muted).lineLimit(1)
                        Steps(state: context.state)
                    }
                    .padding(.horizontal, 6)
                }
            } compactLeading: {
                Eyes(mood: context.state.mood).frame(width: 22, height: 9)
            } compactTrailing: {
                Clock(state: context.state).font(Ink.font(14, .semibold)).frame(maxWidth: 44)
            } minimal: {
                Eyes(mood: context.state.mood).frame(width: 20, height: 8)
            }
            .widgetURL(Board.link(context.attributes.link, or: "vouy://task/\(context.attributes.task)"))
            .keylineTint(Ink.mood(context.state.mood))
        }
    }
}

struct LiveCard: View {
    var state: TaskActivity.ContentState

    var body: some View {
        VStack(spacing: 12) {
            HStack(spacing: 12) {
                Eyes(mood: state.mood, color: .white).frame(width: 36, height: 14).frame(width: 40, height: 40)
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
            if state.ended > 0 {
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
            ForEach(0..<max(state.steps, 0), id: \.self) { n in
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
