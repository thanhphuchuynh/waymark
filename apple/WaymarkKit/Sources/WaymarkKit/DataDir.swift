import Foundation

/// The vault folder: `--data-dir <path>`, else `WAYMARK_DATA_DIR`, else the folder shared with
/// the Tauri app. Only the shared folder uses the Keychain.
public func resolveDataDir(arguments: [String], environment: [String: String]) -> (url: URL, keychain: Bool) {
    if let i = arguments.firstIndex(of: "--data-dir"), i + 1 < arguments.count {
        return (URL(filePath: arguments[i + 1]), false)
    }
    if let d = environment["WAYMARK_DATA_DIR"], !d.isEmpty { return (URL(filePath: d), false) }
    return (URL(filePath: defaultDataDir()), true)
}
