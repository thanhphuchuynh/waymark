import SwiftUI
import WaymarkKit

/// The right panel while a recording is being set up or made. It stays whichever note is open.
struct RecordingPanel: View {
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
            default: recording
            }
        }
        .padding(14)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .task { languages = await Transcribers.languages() }
    }

    @ViewBuilder private var offer: some View {
        Text("\(RecordingSettings.name(of: model.language)) needs a download before it can be transcribed.").font(.headline)
        Text("macOS downloads it from Apple. Your audio stays on this Mac.").font(.caption).foregroundStyle(.secondary)
        languageMenu
        if let error = model.error { Text(error).font(.caption).foregroundStyle(.red) }
        if model.state == .downloading { ProgressView("Downloading…").controlSize(.small) }
        Button("Download") { Task { await model.download() } }
            .buttonStyle(.borderedProminent).disabled(model.state == .downloading)
        Button("Record without transcript") { Task { await model.record() } }.disabled(model.state == .downloading)
        Button("Cancel") { model.cancel() }.buttonStyle(.link)
    }

    @ViewBuilder private var recording: some View {
        let transcribing = recorder.availability == .ready
        Text(transcribing ? "Recording… · Transcribing on this Mac · \(RecordingSettings.name(of: model.liveLanguage))" : "Recording…")
            .font(.headline)
        if !transcribing, model.state == .recording {
            Text(reason).font(.caption).foregroundStyle(.secondary)
        }
        languageMenu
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
            if model.state == .saving { ProgressView().controlSize(.small) }
            Button("Stop") { Task { await model.stop() } }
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

    private var languageMenu: some View { LanguagePicker(language: $model.language, languages: languages) }
}

struct LanguagePicker: View {
    @Binding var language: String
    let languages: [String]

    var body: some View {
        Picker("Language", selection: $language) {
            // The current choice is listed even before (or without) the system's list.
            ForEach(languages.contains(language) ? languages : [language] + languages, id: \.self) {
                Text(RecordingSettings.name(of: $0)).tag($0)
            }
        }
    }
}
