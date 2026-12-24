import AVFoundation
import SwiftUI
import UIKit
import UserNotifications
import WaymarkKit

/// The sheet while a recording is being set up or made, and after one stopped by itself. The
/// note stays usable above it.
struct RecordingSheet: View {
    @Bindable var model: RecordingModel
    @ObservedObject var recorder: Recorder
    @State private var languages: [String] = []

    init(model: RecordingModel) {
        self.model = model
        recorder = model.recorder
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            switch model.state {
            case .offerDownload, .downloading: offer
            case .idle: problem
            default: recording
            }
        }
        .padding(20)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .task { languages = await Transcribers.languages() }
        .presentationDetents([.medium, .large])
        .presentationBackgroundInteraction(.enabled(upThrough: .medium))
        .interactiveDismissDisabled()
    }

    /// Stopped by itself or couldn't start: said here, where the user looks for the recording.
    @ViewBuilder private var problem: some View {
        Text(model.error ?? "").font(.headline)
        Button { model.error = nil } label: { Text("OK").frame(maxWidth: .infinity, minHeight: 44) }
            .buttonStyle(.borderedProminent)
    }

    @ViewBuilder private var offer: some View {
        Text("\(RecordingSettings.name(of: model.language)) needs a download before it can be transcribed.").font(.headline)
        Text("iOS downloads it from Apple. Your audio stays on this iPhone.").font(.caption).foregroundStyle(.secondary)
        LanguagePicker(language: $model.language, languages: languages)
        if let error = model.error { Text(error).font(.caption).foregroundStyle(.red) }
        if model.state == .downloading { ProgressView("Downloading…") }
        Button { Task { await model.download() } } label: { Text("Download").frame(maxWidth: .infinity, minHeight: 44) }
            .buttonStyle(.borderedProminent).disabled(model.state == .downloading)
        Button { Task { await model.record() } } label: { Text("Record without transcript").frame(maxWidth: .infinity, minHeight: 44) }
            .buttonStyle(.bordered).disabled(model.state == .downloading)
        Button { model.cancel() } label: { Text("Cancel").frame(maxWidth: .infinity, minHeight: 44) }
    }

    @ViewBuilder private var recording: some View {
        let transcribing = recorder.availability == .ready
        Text(transcribing ? "Recording… · Transcribing on this iPhone · \(RecordingSettings.name(of: model.liveLanguage))" : "Recording…")
            .font(.headline)
        if !transcribing, model.state == .recording {
            Text(reason).font(.caption).foregroundStyle(.secondary)
        }
        LanguagePicker(language: $model.language, languages: languages)
        if model.state == .recording, model.language != model.liveLanguage {
            Text("The whole recording will be transcribed in \(RecordingSettings.name(of: model.language)) when you stop.")
                .font(.caption).foregroundStyle(.secondary)
        }
        ScrollView {
            Text(recorder.partial).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
        }
        .defaultScrollAnchor(.bottom)
        Gauge(value: Double(recorder.level)) { EmptyView() }
            .gaugeStyle(.accessoryLinearCapacity)
            .accessibilityLabel("Input level")
        HStack {
            Image(systemName: "record.circle.fill").foregroundStyle(.red)
            Text(recordingTime(recorder.elapsed.rounded(.down))).monospacedDigit()
            Spacer()
            if model.state == .saving { ProgressView() }
            #if DEBUG
            if CommandLine.arguments.contains("-fakeRecorder") {
                Button { AudioInterruptions.simulate() } label: { Text("Simulate Interruption").frame(minHeight: 44) }
            }
            #endif
            Button { Task { await model.stop() } } label: { Text("Stop").frame(minWidth: 88, minHeight: 44) }
                .buttonStyle(.borderedProminent)
                .disabled(model.state != .recording)
        }
    }

    private var reason: String {
        switch recorder.availability {
        case .unsupported: Transcribers.unavailableMessage(language: model.liveLanguage)
        case .needsDownload: "Without a transcript"
        default: "Without a transcript: speech recognition isn't allowed."
        }
    }
}

/// What only an iPhone recording meets: calls, Siri and alarms taking the microphone, and the
/// app going to the background (the recording goes on there; see `UIBackgroundModes`).
@MainActor
enum AudioInterruptions {
    static let stoppedByCall = "Recording stopped: a call or another app took the microphone. What was recorded is saved in the note."

    /// Call once at launch.
    static func watch(_ library: Library) {
        let center = NotificationCenter.default
        center.addObserver(forName: AVAudioSession.interruptionNotification, object: nil, queue: .main) { n in
            let type = (n.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt).flatMap(AVAudioSession.InterruptionType.init)
            let options = AVAudioSession.InterruptionOptions(rawValue: n.userInfo?[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0)
            MainActor.assumeIsolated {
                let model = library.recorder
                // Began: the system has stopped the input; what was recorded is in the files already.
                guard type == .ended, model.state == .recording else { return }
                if options.contains(.shouldResume) { model.recorder.restartInput() }   // into the same recording
                else { Task { await model.interrupt(stoppedByCall) } }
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
            // Asked the first time it's needed; refused, the sheet still says it in the app.
            guard (try? await center.requestAuthorization(options: [.alert, .sound])) == true else { return }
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
