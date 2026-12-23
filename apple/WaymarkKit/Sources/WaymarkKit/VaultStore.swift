import Foundation

/// The only way app code touches the Rust `Session`: every call runs off the main thread.
public actor VaultStore {
    private let session: Session

    /// Opens the vault (waiting up to 5 s if another Waymark app holds it).
    /// `keychain` false never touches the Keychain (tests, `--data-dir` libraries).
    /// `options` nil is the Mac app's behaviour.
    public init(dataDir: URL, keychain: Bool, options: SessionOptions? = nil, listener: SessionListener) throws {
        try FileManager.default.createDirectory(at: dataDir, withIntermediateDirectories: true)
        session = if let options {
            try Session.openWith(dataDir: dataDir.path, keychain: keychain, options: options, listener: listener)
        } else {
            try Session.open(dataDir: dataDir.path, keychain: keychain, listener: listener)
        }
    }

    public func run<T: Sendable>(_ body: @Sendable (Session) throws -> T) rethrows -> T {
        try body(session)
    }
}

extension VaultStore {
    /// For calls that wait on the network: off the actor, so other calls don't queue behind
    /// them on it. A sync round still holds the core's vault lock while it talks to the
    /// server (images move without it); a stalled connection is given up on after 30 s and
    /// `shutdown()` stops the retries.
    public nonisolated func network<T: Sendable>(_ body: @escaping @Sendable (Session) throws -> T) async throws -> T {
        try await Task.detached { try body(self.session) }.value
    }

    /// Flushes unsaved text; safe to call from `applicationWillTerminate`.
    public nonisolated func shutdown() { session.shutdown() }
}
