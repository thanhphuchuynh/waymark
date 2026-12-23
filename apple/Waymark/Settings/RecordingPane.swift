import SwiftUI
import WaymarkKit

struct RecordingPane: View {
    @Bindable private var model = library.recorder
    @State private var languages: [String] = []
    @State private var availability: Availability?

    var body: some View {
        Form {
            LanguagePicker(language: $model.language, languages: languages)
            if availability == .unsupported {
                Text(Transcribers.unavailableMessage(language: model.language)).font(.caption).foregroundStyle(.secondary)
            }
            Text("Recordings are transcribed on this Mac. Audio is never sent anywhere to be transcribed.")
                .font(.caption).foregroundStyle(.secondary)
        }
        .formStyle(.grouped)
        .task { languages = await Transcribers.languages() }
        .task(id: model.language) { availability = await library.transcriber.available(language: model.language) }
    }
}
