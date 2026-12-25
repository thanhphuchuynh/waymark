import Foundation
import SwiftUI

/// Recording choices, kept on this device only (not synced).
public enum RecordingSettings {
    private static let key = "recordingLanguage"

    /// The transcription language (BCP 47, e.g. `en-US`); the system's language until chosen.
    public static var language: String {
        get { UserDefaults.standard.string(forKey: key) ?? Locale.current.identifier(.bcp47) }
        set { UserDefaults.standard.set(newValue, forKey: key) }
    }

    /// `language` as the user reads it: "English (United States)".
    public static func name(of language: String) -> String {
        Locale.current.localizedString(forIdentifier: language) ?? language
    }
}

/// The transcription language, from the system's list (Mac and iPhone).
public struct LanguagePicker: View {
    @Binding var language: String
    let languages: [String]

    public init(language: Binding<String>, languages: [String]) {
        _language = language
        self.languages = languages
    }

    public var body: some View {
        Picker("Language", selection: $language) {
            // The current choice is listed even before (or without) the system's list.
            ForEach(languages.contains(language) ? languages : [language] + languages, id: \.self) {
                Text(RecordingSettings.name(of: $0)).tag($0)
            }
        }
    }
}
