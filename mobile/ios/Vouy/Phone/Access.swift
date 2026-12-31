import AVFoundation
import AuthenticationServices
import LocalAuthentication
import Speech
import UIKit
import UserNotifications

extension Phone: ASWebAuthenticationPresentationContextProviding {
    func ask(_ need: Need) {
        let answer: @Sendable (Bool) -> Void = { yes in
            Task { @MainActor in self.send(.allowed(need: need, yes: yes)) }
        }
        switch need {
        case .camera:
            AVCaptureDevice.requestAccess(for: .video, completionHandler: answer)
        case .microphone:
            AVAudioApplication.requestRecordPermission(completionHandler: answer)
        case .speech:
            SFSpeechRecognizer.requestAuthorization { @Sendable in answer($0 == .authorized) }
        case .photos:
            answer(true)
        case .notifications:
            UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .badge, .sound]) { @Sendable yes, _ in
                answer(yes)
                if yes { Task { @MainActor in UIApplication.shared.registerForRemoteNotifications() } }
            }
        case .faceId:
            answer(LAContext().canEvaluatePolicy(.deviceOwnerAuthentication, error: nil))
        }
    }

    func unlock(_ reason: String) {
        let context = LAContext()
        var why: NSError?
        guard context.canEvaluatePolicy(.deviceOwnerAuthentication, error: &why) else {
            return send(.unlocked(yes: why?.domain == LAError.errorDomain && why?.code == LAError.Code.passcodeNotSet.rawValue))
        }
        context.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: reason.isEmpty ? "Open Vouy" : reason) { @Sendable yes, _ in
            Task { @MainActor in self.send(.unlocked(yes: yes)) }
        }
    }

    func signIn(_ link: String, scheme: String) {
        guard let url = URL(string: link) else { return send(.signed(url: "")) }
        let session = ASWebAuthenticationSession(url: url, callback: .customScheme(scheme)) { @Sendable back, _ in
            let text = back?.absoluteString ?? ""
            Task { @MainActor [weak self] in
                self?.signing = nil
                self?.send(.signed(url: text))
            }
        }
        session.prefersEphemeralWebBrowserSession = true
        session.presentationContextProvider = self
        signing = session
        if !session.start() {
            signing = nil
            send(.signed(url: ""))
        }
    }

    nonisolated func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
        MainActor.assumeIsolated { window }
    }
}
