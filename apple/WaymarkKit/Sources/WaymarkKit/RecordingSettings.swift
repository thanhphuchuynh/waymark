import Foundation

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
