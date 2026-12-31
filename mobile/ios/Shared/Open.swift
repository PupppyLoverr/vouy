import AppIntents
import Foundation

struct OpenVouy: AppIntent {
    static let title: LocalizedStringResource = "Open Vouy"
    static let isDiscoverable = false

    @Parameter(title: "Place")
    var place: String

    init() {
        place = "home"
    }

    init(place: String) {
        self.place = place
    }

    func perform() async throws -> some IntentResult & OpensIntent {
        guard let url = URL(string: "vouy://\(place)") else { throw Failed.place }
        return .result(opensIntent: OpenURLIntent(url))
    }

    enum Failed: Error {
        case place
    }
}
