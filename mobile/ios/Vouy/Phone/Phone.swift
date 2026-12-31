import UIKit

@MainActor final class Phone {
    let window: UIWindow
    let cache: URL
    var send: (Event) -> Void = { _ in }

    init(window: UIWindow, cache: URL) {
        self.window = window
        self.cache = cache
    }

    func owns(_ cmd: Cmd) -> Bool {
        switch cmd {
        case .open, .close, .root, .bars, .draw, .scrollTo, .focus, .blur, .pulled, .toast, .web: false
        default: true
        }
    }

    func run(_ cmd: Cmd) -> Bool {
        guard owns(cmd) else { return false }
        switch cmd {
        case .haptic(let tap): haptic(tap)
        case .copy(let text): UIPasteboard.general.string = text
        case .visit(let url): if let url = URL(string: url) { UIApplication.shared.open(url) }
        case .awake(let on): UIApplication.shared.isIdleTimerDisabled = on
        case .theme(let dark): window.overrideUserInterfaceStyle = dark.map { $0 ? .dark : .light } ?? .unspecified
        default: break
        }
        return true
    }

    func watch() {}

    func haptic(_ tap: Tap) {
        switch tap {
        case .light: UIImpactFeedbackGenerator(style: .light).impactOccurred()
        case .medium: UIImpactFeedbackGenerator(style: .medium).impactOccurred()
        case .heavy: UIImpactFeedbackGenerator(style: .heavy).impactOccurred()
        case .select: UISelectionFeedbackGenerator().selectionChanged()
        case .good: UINotificationFeedbackGenerator().notificationOccurred(.success)
        case .warn: UINotificationFeedbackGenerator().notificationOccurred(.warning)
        case .bad: UINotificationFeedbackGenerator().notificationOccurred(.error)
        }
    }
}
