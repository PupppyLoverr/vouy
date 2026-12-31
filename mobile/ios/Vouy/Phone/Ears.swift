import AVFoundation
import Speech

@MainActor final class Ears {
    weak var phone: Phone?
    private let engine = AVAudioEngine()
    private var request: SFSpeechAudioBufferRecognitionRequest?
    private var task: SFSpeechRecognitionTask?
    private var recognizer: SFSpeechRecognizer?

    func start() {
        stop()
        SFSpeechRecognizer.requestAuthorization { @Sendable state in
            Task { @MainActor in
                guard state == .authorized else { return self.fail("Speech recognition is off for Vouy in Settings.") }
                AVAudioApplication.requestRecordPermission { @Sendable yes in
                    Task { @MainActor in yes ? self.begin() : self.fail("The microphone is off for Vouy in Settings.") }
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
        }
        engine.prepare()
        do {
            try engine.start()
        } catch {
            return fail("The microphone could not start.")
        }
        task = recognizer.recognitionTask(with: request) { @Sendable result, error in
            let text = result?.bestTranscription.formattedString
            let done = result?.isFinal ?? false
            let failed = error != nil
            Task { @MainActor in
                if let text { self.phone?.send(.heard(text: text, done: done)) }
                if done || failed { self.end() }
                if failed && text == nil { self.phone?.send(.heardError(reason: "Vouy could not hear that.")) }
            }
        }
    }

    func stop() {
        guard request != nil else { return }
        request?.endAudio()
        engine.stop()
        engine.inputNode.removeTap(onBus: 0)
    }

    private func end() {
        if engine.isRunning {
            engine.stop()
            engine.inputNode.removeTap(onBus: 0)
        }
        request = nil
        task = nil
    }

    private func fail(_ reason: String) {
        end()
        phone?.send(.heardError(reason: reason))
    }
}
