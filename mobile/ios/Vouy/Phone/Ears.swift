import AVFoundation
import Speech
import UIKit

@MainActor final class Ears {
    weak var phone: Phone?
    private lazy var engine = AVAudioEngine()
    private var request: SFSpeechAudioBufferRecognitionRequest?
    private var task: SFSpeechRecognitionTask?
    private var recognizer: SFSpeechRecognizer?
    private var round = 0
    private var live = false
    private var watching = false
    private var said = ""
    private var before = ""
    var on: Bool { request != nil }

    func start() {
        before = ""
        listen()
    }

    func revive() {
        guard live, !engine.isRunning else { return }
        before = said
        listen()
    }

    private func watch() {
        guard !watching else { return }
        watching = true
        _ = NotificationCenter.default.addObserver(forName: .AVAudioEngineConfigurationChange, object: engine, queue: .main) { @Sendable _ in
            MainActor.assumeIsolated { self.revive() }
        }
    }

    private func joined(_ text: String) -> String {
        before.isEmpty || text.isEmpty ? before + text : before + " " + text
    }

    private func listen() {
        stop()
        said = before
        task?.cancel()
        round += 1
        let mine = round
        SFSpeechRecognizer.requestAuthorization { @Sendable state in
            Task { @MainActor in
                guard mine == self.round else { return }
                guard state == .authorized else { return self.deny(.speech) }
                AVAudioApplication.requestRecordPermission { @Sendable yes in
                    Task { @MainActor in
                        guard mine == self.round else { return }
                        yes ? self.begin() : self.deny(.microphone)
                    }
                }
            }
        }
    }

    private func begin() {
        guard let recognizer = SFSpeechRecognizer(locale: Locale.current) ?? SFSpeechRecognizer(locale: Locale(identifier: "en-US")), recognizer.isAvailable else {
            return fail("Speech recognition is not available right now.")
        }
        self.recognizer = recognizer
        let session = AVAudioSession.sharedInstance()
        if session.category != .playAndRecord {
            try? session.setCategory(.playAndRecord, mode: .measurement, options: [.duckOthers, .defaultToSpeaker, .allowBluetoothHFP])
        }
        try? session.setActive(true, options: .notifyOthersOnDeactivation)
        let request = SFSpeechAudioBufferRecognitionRequest()
        request.shouldReportPartialResults = true
        request.requiresOnDeviceRecognition = recognizer.supportsOnDeviceRecognition
        request.addsPunctuation = true
        self.request = request
        let input = engine.inputNode
        let format = input.outputFormat(forBus: 0)
        guard format.sampleRate > 0 else { return fail("No microphone found.") }
        input.removeTap(onBus: 0)
        nonisolated(unsafe) let feed = request
        input.installTap(onBus: 0, bufferSize: 1024, format: format) { @Sendable buffer, _ in
            feed.append(buffer)
            let loud = Loud.measure(buffer)
            DispatchQueue.main.async { Loud.push(loud) }
        }
        Loud.begin()
        watch()
        engine.prepare()
        do {
            try engine.start()
        } catch {
            return fail("The microphone could not start.")
        }
        live = true
        let mine = round
        task = recognizer.recognitionTask(with: request) { @Sendable result, error in
            let text = result?.bestTranscription.formattedString
            let done = result?.isFinal ?? false
            let failed = error != nil
            Task { @MainActor in
                guard mine == self.round else { return }
                if let text {
                    self.said = self.joined(text)
                    self.phone?.send(.heard(text: self.said, done: done))
                }
                if done || failed { self.end() }
                if failed && text == nil { self.phone?.send(.heardError(reason: "Vouy could not hear that.")) }
            }
        }
    }

    func stop() {
        live = false
        guard request != nil else {
            round += 1
            return
        }
        request?.endAudio()
        engine.stop()
        engine.inputNode.removeTap(onBus: 0)
    }

    private func end() {
        live = false
        Loud.finish()
        if engine.isRunning {
            engine.stop()
            engine.inputNode.removeTap(onBus: 0)
        }
        request = nil
        task = nil
        phone?.voice.rest()
    }

    private func fail(_ reason: String) {
        end()
        phone?.send(.heardError(reason: reason))
    }

    private func deny(_ need: Need) {
        end()
        phone?.send(.allowed(need: need, yes: false))
    }
}

@MainActor enum Loud {
    static var heard: [Float]?
    private static let shown = NSHashTable<LevelItem>.weakObjects()

    static func follow(_ item: LevelItem) {
        shown.add(item)
    }

    static func begin() {
        heard = []
        redraw()
    }

    static func finish() {
        heard = nil
    }

    static func push(_ loud: Float) {
        guard heard != nil else { return }
        heard?.append(loud)
        if let n = heard?.count, n > 200 { heard?.removeFirst(n - 200) }
        redraw()
    }

    private static func redraw() {
        for item in shown.allObjects where item.window != nil { item.place() }
    }

    nonisolated static func measure(_ buffer: AVAudioPCMBuffer) -> Float {
        guard let samples = buffer.floatChannelData?[0], buffer.frameLength > 0 else { return 0 }
        var sum: Float = 0
        for i in 0 ..< Int(buffer.frameLength) { sum += samples[i] * samples[i] }
        let decibels = 10 * log10(max(sum / Float(buffer.frameLength), 1e-9))
        return min(max((decibels + 52) / 40, 0), 1)
    }
}
