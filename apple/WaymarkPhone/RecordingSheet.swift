import SwiftUI
import UIKit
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
            case .idle: if model.error != nil { problem }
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
