import AVFoundation

@MainActor final class Voice: NSObject, AVSpeechSynthesizerDelegate, AVAudioPlayerDelegate {
    weak var phone: Phone?
    private var made: AVSpeechSynthesizer?
    private var calling = false
    private var player: AVAudioPlayer?
    private var now: ObjectIdentifier?

    private var synth: AVSpeechSynthesizer {
        if let made { return made }
        let new = AVSpeechSynthesizer()
        new.delegate = self
        made = new
        return new
    }

    private var speaking: Bool { made?.isSpeaking == true }

    func speak(_ text: String, voice name: String, rate: Float) {
        now = nil
        if speaking { made?.stopSpeaking(at: .immediate) }
        let session = AVAudioSession.sharedInstance()
        if !calling, session.category != .playAndRecord { try? session.setCategory(.playback, mode: .spokenAudio, options: [.duckOthers]) }
        try? session.setActive(true)
        let line = AVSpeechUtterance(string: text)
        let part = Cast.part(name)
        if let part {
            line.voice = part.voice ?? AVSpeechSynthesisVoice(language: nil)
            line.pitchMultiplier = part.pitch
        } else {
            line.voice = AVSpeechSynthesisVoice(identifier: name) ?? AVSpeechSynthesisVoice(language: name.isEmpty ? nil : name)
        }
        let speed = (rate > 0 ? rate : AVSpeechUtteranceDefaultSpeechRate) * (part?.pace ?? 1)
        line.rate = min(AVSpeechUtteranceMaximumSpeechRate, max(AVSpeechUtteranceMinimumSpeechRate, speed))
        now = ObjectIdentifier(line)
        synth.speak(line)
    }

    func resume() {
        guard calling || made?.isPaused == true || player != nil else { return }
        try? AVAudioSession.sharedInstance().setActive(true)
        if made?.isPaused == true { made?.continueSpeaking() }
        if let player, !player.isPlaying { player.play() }
    }

    func hush() {
        now = nil
        made?.stopSpeaking(at: .immediate)
        player?.stop()
        player = nil
        rest()
    }

    func play(_ path: String) {
        now = nil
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
            now = nil
            made?.stopSpeaking(at: .immediate)
            try? session.overrideOutputAudioPort(.none)
            try? session.setActive(false, options: .notifyOthersOnDeactivation)
            try? session.setCategory(.playback, mode: .spokenAudio, options: [.duckOthers])
        }
    }

    nonisolated func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didFinish utterance: AVSpeechUtterance) {
        ended(ObjectIdentifier(utterance))
    }

    nonisolated func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didCancel utterance: AVSpeechUtterance) {
        ended(ObjectIdentifier(utterance))
    }

    nonisolated private func ended(_ line: ObjectIdentifier) {
        Task { @MainActor in
            guard line == self.now else { return }
            self.now = nil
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

@MainActor enum Cast {
    private struct Sound {
        let name: String
        let gender: AVSpeechSynthesisVoiceGender
        let pitch: Float
        let pace: Float
    }

    private static let roles = [
        Sound(name: "reed", gender: .male, pitch: 0.88, pace: 0.94),
        Sound(name: "isla", gender: .female, pitch: 1.12, pace: 1.08),
        Sound(name: "marlow", gender: .male, pitch: 0.97, pace: 1),
        Sound(name: "june", gender: .female, pitch: 0.95, pace: 0.92),
    ]
    private static var made: (language: String, voices: [String: AVSpeechSynthesisVoice], shared: Bool)?

    static func part(_ name: String) -> (voice: AVSpeechSynthesisVoice?, pitch: Float, pace: Float)? {
        guard let role = roles.first(where: { $0.name == name }) else { return nil }
        let language = AVSpeechSynthesisVoice.currentLanguageCode()
        if made?.language != language { made = cast(language) }
        let shared = made?.shared ?? true
        return (made?.voices[name], shared ? role.pitch : 1, shared ? role.pace : 1)
    }

    private static func cast(_ language: String) -> (language: String, voices: [String: AVSpeechSynthesisVoice], shared: Bool) {
        let base = language.split(separator: "-").first.map(String.init) ?? language
        let all = AVSpeechSynthesisVoice.speechVoices()
            .filter { v in
                v.language.split(separator: "-").first.map(String.init) == base && !v.voiceTraits.contains(.isNoveltyVoice) && !v.voiceTraits.contains(.isPersonalVoice)
            }
            .sorted { a, b in
                let x = (a.quality.rawValue, a.language == language ? 1 : 0)
                let y = (b.quality.rawValue, b.language == language ? 1 : 0)
                return x != y ? x > y : a.identifier < b.identifier
            }
        let store = UserDefaults.standard
        var voices: [String: AVSpeechSynthesisVoice] = [:]
        var used = Set<String>()
        for role in roles {
            if let id = store.string(forKey: "voice.\(role.name).\(language)"), !used.contains(id), let v = all.first(where: { $0.identifier == id }) {
                voices[role.name] = v
                used.insert(id)
            }
        }
        for role in roles where voices[role.name] == nil {
            let free = all.filter { !used.contains($0.identifier) }
            if let v = free.first(where: { $0.gender == role.gender }) ?? free.first(where: { $0.gender == .unspecified }) ?? free.first {
                voices[role.name] = v
                used.insert(v.identifier)
                store.set(v.identifier, forKey: "voice.\(role.name).\(language)")
            } else if let v = all.first {
                voices[role.name] = v
            }
        }
        return (language, voices, used.count < roles.count)
    }
}
