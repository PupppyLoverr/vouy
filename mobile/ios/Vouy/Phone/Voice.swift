import AVFoundation

@MainActor final class Voice: NSObject, AVSpeechSynthesizerDelegate, AVAudioPlayerDelegate {
    weak var phone: Phone?
    private var made: AVSpeechSynthesizer?
    private var calling = false
    private var player: AVAudioPlayer?

    private var synth: AVSpeechSynthesizer {
        if let made { return made }
        let new = AVSpeechSynthesizer()
        new.delegate = self
        made = new
        return new
    }

    private var speaking: Bool { made?.isSpeaking == true }

    func speak(_ text: String, voice name: String, rate: Float) {
        if speaking { made?.stopSpeaking(at: .immediate) }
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
        made?.stopSpeaking(at: .immediate)
        player?.stop()
        player = nil
        rest()
    }

    func play(_ path: String) {
        if speaking { made?.stopSpeaking(at: .immediate) }
        player?.stop()
        let session = AVAudioSession.sharedInstance()
        if !calling, session.category != .playAndRecord { try? session.setCategory(.playback, mode: .default, options: [.duckOthers]) }
        try? session.setActive(true)
        guard let next = try? AVAudioPlayer(contentsOf: URL(fileURLWithPath: path)) else {
            player = nil
            phone?.send(.spoke)
            return
        }
        next.delegate = self
        player = next
        next.play()
    }

    func rest() {
        guard !calling, !speaking, player?.isPlaying != true, phone?.ears.on != true else { return }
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
            made?.stopSpeaking(at: .immediate)
            try? session.setActive(false, options: .notifyOthersOnDeactivation)
        }
    }

    nonisolated func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didFinish utterance: AVSpeechUtterance) {
        Task { @MainActor in
            self.rest()
            self.phone?.send(.spoke)
        }
    }

    nonisolated func audioPlayerDidFinishPlaying(_ player: AVAudioPlayer, successfully flag: Bool) {
        Task { @MainActor in
            self.player = nil
            self.rest()
            self.phone?.send(.spoke)
        }
    }
}
