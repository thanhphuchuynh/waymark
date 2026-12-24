import AVFoundation
import UIKit
import UserNotifications
import WaymarkKit

/// What only an iPhone recording meets: calls, Siri and alarms taking the microphone, and the
/// app going to the background (the recording goes on there; see `UIBackgroundModes`).
@MainActor
enum AudioInterruptions {
    /// Call once at launch.
    static func watch(_ library: Library) {
        let center = NotificationCenter.default
        center.addObserver(forName: AVAudioSession.interruptionNotification, object: nil, queue: .main) { n in
            let type = (n.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt).flatMap(AVAudioSession.InterruptionType.init)
            let options = AVAudioSession.InterruptionOptions(rawValue: n.userInfo?[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0)
            MainActor.assumeIsolated {
                // Began: the system has stopped the input; what was recorded is in the files already.
                guard let type else { return }
                Task { await library.recorder.interruption(began: type == .began, resume: options.contains(.shouldResume)) }
            }
        }
        // Speech recognition may stop in the background: the whole file is transcribed after Stop.
        center.addObserver(forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated {
                if library.recorder.state == .recording { library.recorder.transcribeFileAfterStop = true }
            }
        }
        library.recorder.onStoppedUnexpectedly = tellIfAway
    }

    /// The sheet shows the reason; someone not looking at the app gets a notification too.
    private static func tellIfAway(_ message: String) {
        guard UIApplication.shared.applicationState != .active else { return }
        let content = UNMutableNotificationContent()
        content.title = "Waymark"
        content.body = message
        content.sound = .default
        let request = UNNotificationRequest(identifier: "recording-stopped", content: content, trigger: nil)
        Task {
            let center = UNUserNotificationCenter.current()
            // Provisional: a background app can't show the prompt, so it's delivered quietly to
            // Notification Center. The sheet says it in the app either way.
            guard (try? await center.requestAuthorization(options: [.alert, .sound, .provisional])) == true else { return }
            try? await center.add(request)
        }
    }

    #if DEBUG
    /// A tone in place of the microphone and made-up words in place of speech recognition.
    static func useFakeRecorder(_ library: Library) {
        library.transcriber = FakeTranscriber(text: "Hello from the fake recorder. These words are made up. Tap any word to jump there.")
        library.recorder = RecordingModel(library: library, input: { ToneInput() }, microphoneAllowed: { true },
                                          requestPermission: { true })
    }

    /// A call that doesn't hand the microphone back, as iOS reports it.
    static func simulate() {
        let session = AVAudioSession.sharedInstance()
        let post = { (type: AVAudioSession.InterruptionType) in
            NotificationCenter.default.post(name: AVAudioSession.interruptionNotification, object: session,
                                            userInfo: [AVAudioSessionInterruptionTypeKey: type.rawValue,
                                                       AVAudioSessionInterruptionOptionKey: UInt(0)])
        }
        post(.began)
        post(.ended)
    }
    #endif
}
