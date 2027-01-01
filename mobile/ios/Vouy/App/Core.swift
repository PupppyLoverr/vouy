import UIKit

@MainActor final class Core {
    let vouy: Vouy
    let bridge: Bridge
    let phone: Phone
    private(set) var stage: Stage!
    private var held: [Cmd] = []
    private var running = false

    init(window: UIWindow) throws {
        let bridge = Bridge()
        let files = FileManager.default
        var dir = files.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("vouy")
        var cache = files.urls(for: .cachesDirectory, in: .userDomainMask)[0].appendingPathComponent("vouy")
        if UserDefaults.standard.string(forKey: "screen") != nil {
            let shown = files.temporaryDirectory.appendingPathComponent("shown")
            try? files.removeItem(at: shown)
            dir = shown.appendingPathComponent("data")
            cache = shown.appendingPathComponent("cache")
        }
        try? files.createDirectory(at: dir, withIntermediateDirectories: true)
        try? files.createDirectory(at: cache, withIntermediateDirectories: true)
        vouy = try Vouy(host: bridge, dir: dir.path, cache: cache.path, device: UIDevice.current.name)
        Stage.fonts(vouy.fonts())
        self.bridge = bridge
        phone = Phone(window: window, cache: cache)
        phone.send = { [unowned self] event in self.send(event) }
        stage = Stage(window: window) { [unowned self] event in self.send(event) }
        bridge.onWake = { [unowned self] in
            if UIApplication.shared.applicationState == .background {
                self.send(.woke)
            } else {
                self.stage.wake()
            }
        }
    }

    @discardableResult
    func send(_ event: Event) -> [Cmd] {
        dispatch(vouy.event(event: event))
        return []
    }

    func dispatch(_ cmds: [Cmd]) {
        held.append(contentsOf: cmds)
        guard !running else { return }
        running = true
        defer { running = false }
        var draw: [Cmd] = []
        while !held.isEmpty {
            let cmd = held.removeFirst()
            if phone.run(cmd) { continue }
            draw.append(cmd)
            if held.isEmpty || phone.owns(held[0]) {
                let batch = draw
                draw = []
                stage.run(batch)
            }
        }
    }
}
