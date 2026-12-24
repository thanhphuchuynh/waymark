import AVFoundation
import Foundation

/// The only way app code touches the Rust `Session`: every call runs off the main thread.
public actor VaultStore {
    private let session: Session
    private let dataDir: URL

    /// Opens the vault (waiting up to 5 s if another Waymark app holds it).
    /// `keychain` false never touches the Keychain (tests, `--data-dir` libraries).
    /// `options` nil is the Mac app's behaviour.
    public init(dataDir: URL, keychain: Bool, options: SessionOptions? = nil, listener: SessionListener) throws {
        try FileManager.default.createDirectory(at: dataDir, withIntermediateDirectories: true)
        self.dataDir = dataDir
        session = if let options {
            try Session.openWith(dataDir: dataDir.path, keychain: keychain, options: options, listener: listener)
        } else {
            try Session.open(dataDir: dataDir.path, keychain: keychain, listener: listener)
        }
    }

    public func run<T: Sendable>(_ body: @Sendable (Session) throws -> T) rethrows -> T {
        try body(session)
    }

    /// Turns each recording left in progress (the app quit or crashed while recording, or the
    /// add failed) into a new Inbox note, "Recovered recording <date>", holding its card.
    /// Call once at launch, before anything records. Returns how many notes it made.
    public func recoverRecordings() -> Int {
        let fm = FileManager.default
        let dir = Recorder.folder(dataDir)
        let files = (try? fm.contentsOfDirectory(at: dir, includingPropertiesForKeys: [.creationDateKey])) ?? []
        var made = 0
        for base in Set(files.map { $0.deletingPathExtension() }) {
            let m4a = base.appendingPathExtension("m4a"), backup = base.appendingPathExtension("caf")
            let scratch = fm.temporaryDirectory.appending(path: "recovered-\(UUID().uuidString).m4a")
            defer { try? fm.removeItem(at: scratch) }
            let parts = [m4a, backup]
            let started = [m4a, backup].compactMap { try? $0.resourceValues(forKeys: [.creationDateKey]).creationDate }.min() ?? .now
            do {
                guard let bytes = try recoveredAudio(m4a: m4a, backup: backup, scratch: scratch) else {
                    parts.forEach { try? fm.removeItem(at: $0) }   // opened, not a second of sound: nothing to keep
                    continue
                }
                let title = "Recovered recording " + started.formatted(date: .abbreviated, time: .shortened)
                let hash = try session.addMedia(bytes: bytes).hash
                let id = try session.createNote(notebookId: nil).id
                _ = try session.setTitle(id: id, title: title)
                _ = try session.applyEdit(id: id, edits: [TextEdit(from: 0, to: 0, insert: "![\(title)](wm-audio://\(hash))\n")], baseVersion: nil)
                parts.forEach { try? fm.removeItem(at: $0) }
                made += 1
            } catch {
                continue   // kept for the next launch
            }
        }
        return made
    }

    /// The M4A if it was finished, else the PCM copy encoded to M4A; nil only if what opened
    /// holds no sound. A file that won't open (an I/O or protection error) throws: it's kept.
    private func recoveredAudio(m4a: URL, backup: URL, scratch: URL) throws -> Data? {
        let finished = try? AVAudioFile(forReading: m4a)
        if let finished, finished.length > 0 { return try Data(contentsOf: m4a) }
        if FileManager.default.fileExists(atPath: backup.path) {
            // Written with every buffer the M4A got, so an empty copy means no sound in either.
            guard try AVAudioFile(forReading: backup).length > 0 else { return nil }
            try Recorder.encode(backup, to: scratch)
            return try Data(contentsOf: scratch)
        }
        guard finished != nil else { throw CocoaError(.fileReadUnknown, userInfo: [NSURLErrorKey: m4a]) }
        return nil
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
