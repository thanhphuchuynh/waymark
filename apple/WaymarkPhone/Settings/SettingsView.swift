import SwiftUI
import UniformTypeIdentifiers
import WaymarkKit

struct SettingsView: View {
    let library: Library
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                NavigationLink { SyncSettings(library: library) } label: {
                    LabeledContent {
                        Text(syncLine(library.sync, folderExists: true, syncing: library.syncing, now: .now).title)
                    } label: {
                        Label("Sync", systemImage: "arrow.triangle.2.circlepath")
                    }
                }
                NavigationLink { LockedNotesSettings(library: library) } label: { Label("Locked Notes", systemImage: "lock") }
                NavigationLink { EditorSettings() } label: { Label("Editor", systemImage: "textformat") }
                NavigationLink { RecordingSettingsView(model: library.recorder, transcriber: library.transcriber) } label: {
                    Label("Recording", systemImage: "mic")
                }
                NavigationLink { AboutView() } label: { Label("About", systemImage: "info.circle") }
            }
            .navigationTitle("Settings")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
        .recoveryKeySheet(library)
    }
}

/// The transcription language (this iPhone only).
struct RecordingSettingsView: View {
    @Bindable var model: RecordingModel
    let transcriber: any Transcriber
    @State private var languages: [String] = []
    @State private var availability: Availability?

    var body: some View {
        Form {
            Section {
                LanguagePicker(language: $model.language, languages: languages)
            } footer: {
                VStack(alignment: .leading, spacing: 6) {
                    if availability == .unsupported { Text(Transcribers.unavailableMessage(language: model.language)) }
                    Text("Recordings are transcribed on this iPhone. Audio is never sent anywhere to be transcribed.")
                }
            }
        }
        .navigationTitle("Recording")
        .task { languages = await Transcribers.languages() }
        .task(id: model.language) { availability = await transcriber.available(language: model.language) }
    }
}

struct AboutView: View {
    private var version: String {
        let info = Bundle.main.infoDictionary
        return "\(info?["CFBundleShortVersionString"] as? String ?? "") (\(info?["CFBundleVersion"] as? String ?? ""))"
    }
    var body: some View {
        Form {
            LabeledContent("Version", value: version)
            Text("Licensed under either of MIT or Apache-2.0, at your option.").foregroundStyle(.secondary)
        }
        .navigationTitle("About")
    }
}

extension View {
    /// A new account's recovery key, shown once until the user says they saved it. `shown` false
    /// while another sheet is up, which presents it itself.
    func recoveryKeySheet(_ library: Library, shown: Bool = true) -> some View {
        // Only the sheet's button lets go of the key, not a sheet that goes by itself.
        sheet(item: Binding(get: { shown ? library.pendingRecoveryKey : nil }, set: { _ in })) {
            RecoveryKeySheet(key: $0, library: library)
        }
    }
}

struct RecoveryKeySheet: View {
    let key: RecoveryKey
    let library: Library
    var body: some View {
        NavigationStack {
            Form {
                Section {
                    if let account = key.account { Text(account).foregroundStyle(.secondary) }
                    Text(key.key).font(.body.monospaced()).textSelection(.enabled)
                    Button("Copy") {
                        // This iPhone only, not Universal Clipboard, and gone after 2 minutes.
                        UIPasteboard.general.setItems([[UTType.plainText.identifier: key.key]],
                                                      options: [.localOnly: true, .expirationDate: Date.now.addingTimeInterval(120)])
                    }
                } footer: {
                    Text("Save this recovery key. Waymark can't show it again.")
                }
            }
            .navigationTitle("Save your recovery key")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("I’ve saved it") { library.recoveryKeySaved() } } }
        }
        .interactiveDismissDisabled()
    }
}
