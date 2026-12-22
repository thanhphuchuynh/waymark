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
    /// For calls that wait on the network: off the actor, so saving and opening notes don't
    /// queue behind them. The core does its own locking.
    public nonisolated func network<T: Sendable>(_ body: @escaping @Sendable (Session) throws -> T) async throws -> T {
        try await Task.detached { try body(self.session) }.value
    }

    /// Flushes unsaved text; safe to call from `applicationWillTerminate`.
    public nonisolated func shutdown() { session.shutdown() }
}
