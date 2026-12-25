import AVFoundation
import Foundation
import Observation

/// Where a new recording's card goes: where Record was pressed, moved along by what's typed
/// above it. Lost (end of note) once the note changes any other way.
public struct CardPosition: Equatable, Sendable {
    /// UTF-16, in `text`.
    public private(set) var offset: Int
    private var text: String?

    public init(offset: Int, text: String) {
        self.offset = min(max(0, offset), (text as NSString).length)
        self.text = text
    }

    /// The note's text was typed from `old` into `new`.
    public mutating func typed(from old: String, to new: String) {
        guard old == text else { return lost() }
        text = new
        // ponytail: the edit is found by comparing texts, so among identical neighbours
        // (blank lines) the card may land one along.
        guard let e = singleEdit(from: old, to: new), Int(e.from) < offset else { return }
        let length = e.insert.utf16.count
        if Int(e.to) <= offset { offset += length - Int(e.to - e.from) }
        else { offset = Int(e.from) + length }   // typed over a selection around it
    }

    public mutating func lost() { text = nil }

    /// The insertion putting `reference` on its own line of `body`.
    public func edit(in body: String, reference: String) -> TextEdit {
        let s = body as NSString
        func insert(_ at: Int, _ text: String) -> TextEdit { TextEdit(from: UInt32(at), to: UInt32(at), insert: text) }
        func atEnd() -> TextEdit { insert(s.length, (s.length == 0 || body.hasSuffix("\n") ? "" : "\n") + reference + "\n") }
        guard text == body else { return atEnd() }
        var at = offset
        // Inside a fenced block the reference would be code: go after it.
        for run in markdownRuns(body) {
            if case .codeBlock = run.style, at > run.range.location, at < NSMaxRange(run.range) { at = NSMaxRange(run.range) }
        }
        var start = 0, contentsEnd = 0
        s.getLineStart(&start, end: nil, contentsEnd: &contentsEnd, for: NSRange(location: at, length: 0))
        if at == s.length, at == start { return atEnd() }
        return at == start ? insert(at, reference + "\n") : insert(contentsEnd, "\n" + reference)
    }
}

public let lockedRecordMessage = "Remove the lock to record, or record in another note and move it in."

/// The one recording under way, whichever note or window is showing.
@Observable @MainActor
public final class RecordingModel {
    public enum State: Equatable, Sendable { case idle, starting, offerDownload, downloading, recording, saving }

    public private(set) var state = State.idle
    /// The app's way to tell a user who isn't looking that recording stopped by itself.
    @ObservationIgnored public var onStoppedUnexpectedly: (@MainActor (String) -> Void)?
    /// What went wrong, to show once; set to nil when seen.
    public var error: String?
    /// The transcription language (the same as Settings › Recording).
    public var language = RecordingSettings.language {
        didSet { RecordingSettings.language = language }
    }
    /// The language the live transcript is in.
    public private(set) var liveLanguage = ""
    /// The live transcript may have stopped part way (the iPhone app was in the background):
    /// Stop transcribes the whole file instead.
    @ObservationIgnored public var transcribeFileAfterStop = false
    /// Level, time and the live transcript.
    @ObservationIgnored public let recorder: Recorder

    @ObservationIgnored private unowned let library: Library
    @ObservationIgnored private let microphoneAllowed: @Sendable () async -> Bool
    @ObservationIgnored private let requestPermission: @Sendable () async -> Bool
    @ObservationIgnored private var noteId = ""
    @ObservationIgnored private var position = CardPosition(offset: 0, text: "")
    @ObservationIgnored private var interrupted: String?
    @ObservationIgnored private var saving: Task<Void, Never>?

    public init(library: Library,
                input: @escaping () -> AudioInput = { MicrophoneInput() },
                microphoneAllowed: @escaping @Sendable () async -> Bool = { await AVCaptureDevice.requestAccess(for: .audio) },
                requestPermission: @escaping @Sendable () async -> Bool = { await Transcribers.requestPermission() }) {
        self.library = library
        self.microphoneAllowed = microphoneAllowed
        self.requestPermission = requestPermission
        recorder = Recorder(library: library, transcriber: library.transcriber, input: input)
        recorder.onInputLost = { [weak self] in Task { await self?.interrupt() } }
    }

    /// Recording stopped by itself (the microphone went away, a call kept it): keep what there is, and say `why`.
    public func interrupt(_ why: String = "Recording stopped: the microphone was disconnected. What was recorded is saved in the note.") async {
        if state == .starting { interrupted = why }
        guard state == .recording else { return }
        await stop()
        // A failed save already says why.
        if error == nil { error = why }
        onStoppedUnexpectedly?(error ?? "")
    }

    public static let stoppedByCall = "Recording stopped: a call or another app took the microphone. What was recorded is saved in the note."

    /// A call, Siri or an alarm took the microphone (`began`), or let it go: with `resume` (the
    /// system says to carry on) the same recording goes on, else it stops and keeps what there is.
    public func interruption(began: Bool, resume: Bool = false) async {
        recorder.suspended = began && state == .recording
        guard !began, state == .recording else { return }
        if resume { recorder.restartInput() } else { await interrupt(Self.stoppedByCall) }
    }

    /// A recording is written to disk as it goes: never into a locked note.
    public static func canRecord(in meta: NoteMeta) -> Bool { !meta.locked }

    private func refuseLocked() -> Bool {
        let meta = library.allNotes.first { $0.meta.id == noteId }?.meta
        guard library.locking.contains(noteId) || meta.map(Self.canRecord) == false else { return false }
        (state, error) = (.idle, lockedRecordMessage)
        return true
    }

    /// Before note `id` is locked: stops and saves its recording, or closes its offer. Throws if
    /// it couldn't be saved, so the note stays as it is.
    func finish(in id: String) async throws {
        guard noteId == id else { return }
        while state == .starting { try await Task.sleep(for: .milliseconds(50)) }
        cancel()
        let before = error
        await stop()
        if let error, error != before { throw WaymarkError.Invalid(message: error) }
    }

    /// Record was pressed with the caret at `offset` of `text`, note `noteId`'s text.
    public func start(noteId: String, at offset: Int, in text: String) async {
        guard state == .idle else { return }
        state = .starting
        (self.noteId, position, error, interrupted, transcribeFileAfterStop) = (noteId, CardPosition(offset: offset, text: text), nil, nil, false)
        if refuseLocked() { return }
        if !library.transcriber.permitted { _ = await requestPermission() }
        if library.transcriber.permitted, await library.transcriber.available(language: language) == .needsDownload {
            state = .offerDownload
            return
        }
        await record()
    }

    /// The offer's Download: the system installs the model, then recording starts.
    public func download() async {
        guard state == .offerDownload else { return }
        state = .downloading
        error = nil
        do { try await Transcribers.download(language: language) } catch {
            if state == .downloading { (state, self.error) = (.offerDownload, "The download failed.") }
            return
        }
        if state == .downloading { await record() }
    }

    /// "Record without transcript" (or with one, if a language picked meanwhile can).
    public func record() async {
        guard state != .idle, state != .recording, state != .saving else { return }
        if refuseLocked() { return }   // locked while the download was offered
        state = .starting
        library.audio.stop()   // playing takes the iPhone's audio session from the microphone
        guard await microphoneAllowed() else {
            (state, error) = (.idle, "Waymark isn't allowed to use the microphone. Allow it in \(settingsApp) › Privacy & Security › Microphone.")
            return
        }
        do {
            liveLanguage = language
            try await recorder.start(noteId: noteId, language: liveLanguage)
            state = .recording
            if let interrupted { await interrupt(interrupted) }
        } catch {
            (state, self.error) = (.idle, "Recording couldn't start. Check that a microphone is connected.")
        }
    }

    /// Closes the download offer.
    public func cancel() {
        if state == .offerDownload || state == .downloading { state = .idle }
    }

    /// Stops and puts the card in the note. Waits for a stop already under way.
    public func stop() async {
        if state == .recording {
            state = .saving
            saving = Task { await save() }
        }
        await saving?.value
    }

    private func save() async {
        defer { (state, position) = (.idle, CardPosition(offset: 0, text: "")) }   // no note text left behind
        defer { recorder.inUse = nil }
        // A language changed mid-way: the live text is in the old one, so transcribe the file instead.
        let result: RecordingResult
        do {
            result = try await recorder.stop(keepTranscript: language == liveLanguage && !transcribeFileAfterStop, keepFiles: true)
        } catch RecorderError.noteLocked {
            return await addToLockedNote()
        } catch {
            self.error = "The recording couldn't be saved. Waymark will try to recover it next time it opens."
            return
        }
        do {
            await library.drain()   // typing still queued
            let id = try await library.insertRecording(result, into: noteId, at: position)
            recorder.removeFiles()
            await library.mediaText.enqueue(noteId: id, hash: result.hash, kind: .audio)   // skips one that has its text
        } catch {
            let noteId = noteId
            if (try? await library.run({ try $0.isLocked(noteId) })) == true { return await addToLockedNote() }
            self.error = "The recording couldn't be added to a note."
        }
    }

    /// The note locked while recording (by sync): sealed into it now if its key is held, else
    /// at the next unlock. Never into another note.
    private func addToLockedNote() async {
        let (name, dataDir) = (recorder.inUse, library.dataDir)
        recorder.inUse = nil
        await library.recoverLockedRecordings()
        guard let name, let dataDir,
              FileManager.default.fileExists(atPath: Recorder.folder(dataDir).appending(path: "\(name).note").path) else { return }
        error = "This note is locked. The recording is added to it when you unlock."
    }

    /// Note `id` was typed into.
    func typed(_ id: String, from old: String, to new: String) {
        if state != .idle, id == noteId { position.typed(from: old, to: new) }
    }

    /// Note `id` took text from elsewhere (sync, an agent, another window).
    func changedElsewhere(_ id: String) {
        if state != .idle, id == noteId { position.lost() }
    }

    /// The Transcribe button on a card. Returns why it couldn't, else nil.
    public func transcribe(noteId: String, hash: String) async -> String? {
        let t = library.transcriber
        if !t.permitted { _ = await requestPermission() }
        guard t.permitted else { return "Speech recognition isn't allowed. Allow it in \(settingsApp) › Privacy & Security." }
        switch await t.available(language: language) {
        case .unsupported: return Transcribers.unavailableMessage(language: language)
        case .needsDownload:
            do { try await Transcribers.download(language: language) } catch { return "The download failed." }
        case .ready: break
        }
        await library.mediaText.enqueue(noteId: noteId, hash: hash, kind: .audio)
        await library.mediaText.idle()
        return await library.transcript(noteId: noteId, hash: hash) == nil ? "Couldn't transcribe this recording." : nil
    }
}

extension Library {
    /// Adds the card to the note (to a new note if that one is gone); returns the note's id.
    func insertRecording(_ r: RecordingResult, into noteId: String, at position: CardPosition) async throws -> String {
        let reference = "![\(r.title)](wm-audio://\(r.hash))"
        let id: String
        do {
            try await run { s in
                let n = try s.note(id: noteId)
                _ = try s.applyEdit(id: noteId, edits: [position.edit(in: n.body, reference: reference)], baseVersion: n.version)
            }
            id = noteId
        } catch {
            // A locked note's recording never goes into a new plain note.
            if try await run({ try $0.isLocked(noteId) }) { throw error }
            id = try await run { s in
                let id = try s.createNote(notebookId: nil).id
                _ = try s.applyEdit(id: id, edits: [TextEdit(from: 0, to: 0, insert: reference + "\n")], baseVersion: nil)
                return id
            }
        }
        await noteReplaced(id)
        await refresh()
        return id
    }

    /// A recording's transcript; nil when it has none.
    public func transcript(noteId: String, hash: String) async -> (text: String, words: [Word])? {
        guard case .transcript(_, let text, let words) = try? await run({ try $0.mediaText(noteId: noteId, hash: hash) }) else { return nil }
        return (text, words)
    }
}

#if os(iOS)
private let settingsApp = "Settings"
#else
private let settingsApp = "System Settings"
#endif

// MARK: Showing transcripts

/// The word being spoken at `time`: the last one started by then.
public func wordIndex(at time: TimeInterval, in words: [Word]) -> Int? {
    words.lastIndex { Double($0.startMs) <= time * 1000 + 1 } ?? (words.isEmpty ? nil : 0)
}

/// The words in lines (a sentence, a pause or 12 words ends one), as index ranges.
public func transcriptLines(_ text: String, _ words: [Word]) -> [Range<Int>] {
    let s = text as NSString
    var lines: [Range<Int>] = [], first = 0
    for i in words.indices {
        let end = i + 1 < words.count ? Int(words[i + 1].from) : s.length
        let tail = s.substring(with: NSRange(location: Int(words[i].from), length: max(0, min(end, s.length) - Int(words[i].from))))
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let pause = i + 1 < words.count && Int(words[i + 1].startMs) - Int(words[i].endMs) > 1500
        if i + 1 == words.count || pause || i - first == 11 || tail.last.map({ ".?!。？！".contains($0) }) == true {
            lines.append(first..<i + 1)
            first = i + 1
        }
    }
    return lines
}
