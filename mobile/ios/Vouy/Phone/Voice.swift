import AVFoundation

@MainActor final class Voice: NSObject, AVSpeechSynthesizerDelegate {
    weak var phone: Phone?
    private let synth = AVSpeechSynthesizer()
    private var calling = false

    override init() {
        super.init()
        synth.delegate = self
    }

    func speak(_ text: String, voice name: String, rate: Float) {
        if synth.isSpeaking { synth.stopSpeaking(at: .immediate) }
        let session = AVAudioSession.sharedInstance()
        if !calling, session.category != .playAndRecord { try? session.setCategory(.playback, mode: .spokenAudio, options: [.duckOthers]) }
        try? session.setActive(true)
        let line = AVSpeechUtterance(string: text)
        line.voice = AVSpeechSynthesisVoice(identifier: name) ?? AVSpeechSynthesisVoice(language: name.isEmpty ? nil : name)
        let speed = rate > 0 ? rate : 1
        line.rate = min(AVSpeechUtteranceMaximumSpeechRate, max(AVSpeechUtteranceMinimumSpeechRate, AVSpeechUtteranceDefaultSpeechRate * speed))
        synth.speak(line)
    }

    func hush() {
        synth.stopSpeaking(at: .immediate)
        rest()
    }

    func rest() {
        guard !calling, !synth.isSpeaking, phone?.ears.on != true else { return }
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    func call(_ on: Bool, speaker: Bool) {
        let session = AVAudioSession.sharedInstance()
        calling = on
        if on {
            var options: AVAudioSession.CategoryOptions = [.allowBluetoothHFP, .allowBluetoothA2DP]
            if speaker { options.insert(.defaultToSpeaker) }
            try? session.setCategory(.playAndRecord, mode: .voiceChat, options: options)
            try? session.setActive(true)
            try? session.overrideOutputAudioPort(speaker ? .speaker : .none)
        } else {
            synth.stopSpeaking(at: .immediate)
            try? session.setActive(false, options: .notifyOthersOnDeactivation)
        }
    }

    nonisolated func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didFinish utterance: AVSpeechUtterance) {
        Task { @MainActor in
            self.rest()
            self.phone?.send(.spoke)
        }
    }
}
