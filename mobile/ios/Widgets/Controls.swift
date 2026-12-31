import AppIntents
import SwiftUI
import WidgetKit

struct TalkControl: ControlWidget {
    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: "uy.vo.mobile.talk") {
            ControlWidgetButton(action: OpenVouy(place: "voice")) {
                Label("Talk to Vouy", systemImage: "mic")
            }
        }
        .displayName("Talk to Vouy")
        .description("Start talking to Vouy.")
    }
}

struct PhotoControl: ControlWidget {
    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: "uy.vo.mobile.photo") {
            ControlWidgetButton(action: OpenVouy(place: "camera")) {
                Label("Show Vouy", systemImage: "camera")
            }
        }
        .displayName("Show Vouy")
        .description("Take a photo and start a task with it.")
    }
}
