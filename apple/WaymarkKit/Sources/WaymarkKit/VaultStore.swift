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
    /// add failed) into a new Inbox note, "Recovered recording <date>", holding its card. One
    /// whose note is locked goes into that note instead, and waits while its key isn't held.
    /// Call at launch, before anything records. Returns how many notes it made.
    public func recoverRecordings() -> Int { recover(lockedOnly: false, except: nil).made }

    /// After an unlock: the recordings waiting for a locked note, except the one under way.
    func attachLockedRecordings(except inUse: String?) -> [(noteId: String, hash: String)] {
        recover(lockedOnly: true, except: inUse).attached
    }

    private func recover(lockedOnly: Bool, except inUse: String?) -> (made: Int, attached: [(noteId: String, hash: String)]) {
        let fm = FileManager.default
        let dir = Recorder.folder(dataDir)
        let files = (try? fm.contentsOfDirectory(at: dir, includingPropertiesForKeys: [.creationDateKey])) ?? []
        var made = 0
        var attached: [(noteId: String, hash: String)] = []
        for base in Set(files.map { $0.deletingPathExtension() }) where base.lastPathComponent != inUse {
            let m4a = base.appendingPathExtension("m4a"), backup = base.appendingPathExtension("caf")
            let sidecar = base.appendingPathExtension("note")
            let scratch = fm.temporaryDirectory.appending(path: "recovered-\(UUID().uuidString).m4a")
            defer { try? fm.removeItem(at: scratch) }
            let started = [m4a, backup].compactMap { try? $0.resourceValues(forKeys: [.creationDateKey]).creationDate }.min() ?? .now
            do {
                // A sidecar that won't read throws: better kept than added as plain.
                let noteId = fm.fileExists(atPath: sidecar.path) ? try String(contentsOf: sidecar, encoding: .utf8) : nil
                let locked = try noteId.map(session.isLocked) ?? false
                if lockedOnly && !locked { continue }
                // Without its key this throws: the files wait, and nothing is read or written.
                if locked, let noteId { _ = try session.note(id: noteId) }
                guard fm.fileExists(atPath: m4a.path) || fm.fileExists(atPath: backup.path),
                      let bytes = try recoveredAudio(m4a: m4a, backup: backup, scratch: scratch) else {
                    Recorder.remove(base)   // no sound, or only the sidecar: nothing to keep
                    continue
                }
                let date = started.formatted(date: .abbreviated, time: .shortened)
                if locked, let noteId {
                    let hash = try session.addMediaFor(noteId: noteId, bytes: bytes).hash
                    let note = try session.note(id: noteId)
                    if !note.body.contains(hash) {
                        let card = CardPosition(offset: 0, text: "").edit(in: note.body, reference: "![Recording \(date)](wm-audio://\(hash))")
                        _ = try session.applyEdit(id: noteId, edits: [card], baseVersion: note.version)
                    }
                    // The files are the only other copy: they go once the card is on disk.
                    guard session.saveNow() == nil else { continue }
                    attached.append((noteId, hash))
                } else {
                    let title = "Recovered recording " + date
                    let hash = try session.addMedia(bytes: bytes).hash
                    let id = try session.createNote(notebookId: nil).id
                    _ = try session.setTitle(id: id, title: title)
                    _ = try session.applyEdit(id: id, edits: [TextEdit(from: 0, to: 0, insert: "![\(title)](wm-audio://\(hash))\n")], baseVersion: nil)
                    made += 1
                }
                Recorder.remove(base)
            } catch {
                continue   // kept for the next launch or unlock
            }
        }
        return (made, attached)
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

extension Session {
    /// From the list, so it answers without the key. False for a note that is gone.
    func isLocked(_ id: String) throws -> Bool {
        try [false, true].contains { trashed in
            try listNotes(filter: NoteFilter(notebookId: nil, tag: nil, status: nil, trashed: trashed))
                .contains { $0.meta.id == id && $0.meta.locked }
        }
    }
}
