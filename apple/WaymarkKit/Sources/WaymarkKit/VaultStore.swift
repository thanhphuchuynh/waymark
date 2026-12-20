import Foundation

/// The only way app code touches the Rust `Session`: every call runs off the main thread.
public actor VaultStore {
    private let session: Session

    /// Opens the vault (waiting up to 5 s if another Waymark app holds it).
    /// `keychain` false never touches the Keychain (tests, `--data-dir` libraries).
    public init(dataDir: URL, keychain: Bool, listener: SessionListener) throws {
        try FileManager.default.createDirectory(at: dataDir, withIntermediateDirectories: true)
        session = try Session.open(dataDir: dataDir.path, keychain: keychain, listener: listener)
    }

    public func run<T: Sendable>(_ body: @Sendable (Session) throws -> T) rethrows -> T {
        try body(session)
    }
}

extension VaultStore {
    /// Flushes unsaved text; safe to call from `applicationWillTerminate`.
    public nonisolated func shutdown() { session.shutdown() }
}
