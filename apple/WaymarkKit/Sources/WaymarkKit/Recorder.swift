@preconcurrency import AVFoundation
import Foundation

/// Where audio comes from while recording.
public protocol AudioInput: AnyObject {
    /// The mono format `start` delivers.
    func format() throws -> AVAudioFormat
    /// Starts calling `deliver` (on any thread) with fresh buffers.
    func start(_ deliver: @escaping @Sendable (AVAudioPCMBuffer) -> Void) throws
    func stop()
    /// Set by the recorder: called (on any thread) when the hardware changed and delivery stopped.
    var onChange: (@Sendable () -> Void)? { get set }
    /// After `onChange`: delivers again from whatever input there is now; throws if there's none.
    func restart(_ deliver: @escaping @Sendable (AVAudioPCMBuffer) -> Void) throws
}

extension AudioInput {
    public func restart(_ deliver: @escaping @Sendable (AVAudioPCMBuffer) -> Void) throws {
        stop()
        try start(deliver)
    }
}

public enum RecorderError: Error {
    case noMicrophone, notRecording
    /// The note was locked while recording: the files are kept, and only recovery may add them.
    case noteLocked
}

/// The microphone (only ever started by the user pressing Record).
public final class MicrophoneInput: AudioInput {
    private(set) var engine = AVAudioEngine()
    private var observer: NSObjectProtocol?
    public var onChange: (@Sendable () -> Void)? {
        didSet { watch() }
    }
    public init() {}

    /// Only our own engine: the system has stopped it when it posts this.
    private func watch() {
        observer.map(NotificationCenter.default.removeObserver)
        observer = onChange.map { changed in
            NotificationCenter.default.addObserver(forName: .AVAudioEngineConfigurationChange, object: engine, queue: nil) { _ in changed() }
        }
    }

    /// A new engine, so the tap takes the new device's format (the old node can report a stale one).
    public func restart(_ deliver: @escaping @Sendable (AVAudioPCMBuffer) -> Void) throws {
        engine.inputNode.removeTap(onBus: 0)
        engine.stop()
        engine = AVAudioEngine()
        watch()
        try start(deliver)
    }

    public func format() throws -> AVAudioFormat {
        #if os(iOS)
        let session = AVAudioSession.sharedInstance()
        try session.setCategory(.playAndRecord, mode: .default, options: [.defaultToSpeaker, .allowBluetoothHFP])
        try session.setActive(true)
        #endif
        let native = engine.inputNode.outputFormat(forBus: 0)
        guard native.sampleRate > 0, native.channelCount > 0, let mono = AVAudioFormat(standardFormatWithSampleRate: native.sampleRate, channels: 1) else {
            throw RecorderError.noMicrophone
        }
        return mono
    }

    public func start(_ deliver: @escaping @Sendable (AVAudioPCMBuffer) -> Void) throws {
        let input = engine.inputNode
        let native = input.outputFormat(forBus: 0)
        let mono = try format()
        input.installTap(onBus: 0, bufferSize: 4096, format: native) { b, _ in
            // The first channel, copied: the tap reuses its buffer.
            guard let src = b.floatChannelData, let copy = AVAudioPCMBuffer(pcmFormat: mono, frameCapacity: b.frameLength) else { return }
            copy.frameLength = b.frameLength
            copy.floatChannelData![0].update(from: src[0], count: Int(b.frameLength))
            deliver(copy)
        }
        engine.prepare()
        try engine.start()
    }

    public func stop() {
        engine.inputNode.removeTap(onBus: 0)
        engine.stop()
        #if os(iOS)
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        #endif
    }
}

/// A quiet tone in real time, for tests and the `-fakeRecorder` launch argument.
public final class ToneInput: AudioInput {
    private var task: Task<Void, Never>?
    private let rate = AVAudioFormat(standardFormatWithSampleRate: 48000, channels: 1)!
    public var onChange: (@Sendable () -> Void)?
    public init() {}

    public func format() throws -> AVAudioFormat { rate }

    public func start(_ deliver: @escaping @Sendable (AVAudioPCMBuffer) -> Void) throws {
        let format = rate
        task = Task.detached {
            var n = 0
            while !Task.isCancelled {
                guard let b = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 4800) else { return }
                b.frameLength = 4800
                for i in 0..<4800 { b.floatChannelData![0][i] = sin(Float(n + i) * 0.05) * 0.2 }
                n += 4800
                deliver(b)
                try? await Task.sleep(for: .milliseconds(100))
            }
        }
    }

    public func stop() { task?.cancel() }
}

public struct RecordingResult: Sendable, Equatable {
    public let hash: String
    /// Nil when the language can't be transcribed here, speech isn't allowed, or nothing was said.
    public let transcript: MediaTextRecord?
    /// "Recording <date time>", for the card.
    public let title: String
}

/// Records into a note: AAC in M4A, mono, 64 kbps, transcribed as it goes when it can be.
///
/// While recording, `<data-dir>/recordings-in-progress/<uuid>.m4a` is written, with a PCM copy
/// beside it (`.caf`, readable even after a crash: an unfinished M4A isn't). `stop` adds the M4A
/// to the media store and deletes both; anything left is recovered at the next launch
/// (`VaultStore.recoverRecordings`).
@MainActor
public final class Recorder: ObservableObject {
    /// Loudness now, 0…1.
    @Published public private(set) var level: Float = 0
    @Published public private(set) var elapsed: TimeInterval = 0
    /// The transcript so far.
    @Published public private(set) var partial = ""
    @Published public private(set) var isRecording = false
    /// Whether this recording is being transcribed: nil if speech recognition isn't allowed,
    /// else the language's availability (only `.ready` transcribes).
    @Published public private(set) var availability: Availability?

    private let library: Library
    private let transcriber: any Transcriber
    private let makeInput: () -> AudioInput
    private var session: (input: AudioInput, sink: Sink, deliver: @Sendable (AVAudioPCMBuffer) -> Void,
                          noteId: String, title: String, partials: Task<Void, Never>?)?
    private var restarting: Task<Void, Never>?
    /// The files of the recording under way or being saved: recovery leaves them alone.
    var inUse: String?
    /// A call holds the microphone: no restarts until it ends (they'd fail and end the recording).
    var suspended = false {
        didSet { if suspended { restarting?.cancel(); restarting = nil } }
    }
    /// The input went away and couldn't be restarted: call `stop` to keep what was recorded.
    public var onInputLost: (@MainActor () -> Void)?

    public init(library: Library, transcriber: any Transcriber = Transcribers.system, input: @escaping () -> AudioInput = { MicrophoneInput() }) {
        self.library = library
        self.transcriber = transcriber
        self.makeInput = input
    }

    nonisolated static func folder(_ dataDir: URL) -> URL { dataDir.appending(path: "recordings-in-progress") }

    /// Starts recording for `noteId`. Transcribes only if speech is already allowed and
    /// `language` is installed; otherwise the audio is still recorded.
    public func start(noteId: String, language: String) async throws {
        guard !isRecording, let dataDir = library.dataDir else { return }
        isRecording = true   // before the first await: a second press does nothing
        do {
            let allowed = transcriber.permitted
            availability = allowed ? await transcriber.available(language: language) : nil
            let live = availability == .ready ? transcriber.live(language: language) : nil

            let dir = Self.folder(dataDir)
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            let input = makeInput()
            let base = dir.appending(path: UUID().uuidString)
            let sink = try Sink(base: base, format: input.format(), live: live)
            inUse = base.lastPathComponent
            let deliver: @Sendable (AVAudioPCMBuffer) -> Void = { [weak self] b in
                guard let (level, seconds) = sink.write(b) else { return }
                Task { @MainActor in
                    guard let self, self.isRecording else { return }
                    (self.level, self.elapsed) = (level, seconds)
                }
            }
            input.onChange = { [weak self] in Task { @MainActor in self?.restartInput() } }
            do {
                // Whose it is, should the app quit, or the note lock, before it is stored.
                try Data(noteId.utf8).write(to: base.appendingPathExtension("note"), options: .atomic)
                try input.start(deliver)
            } catch {
                _ = sink.close()
                sink.remove()
                throw error
            }
            let partials = live.map { live in
                Task { [weak self] in for await p in live.partials { self?.partial = p } }
            }
            let title = "Recording " + Date().formatted(date: .abbreviated, time: .shortened)
            session = (input, sink, deliver, noteId, title, partials)
            (partial, elapsed, level) = ("", 0, 0)
        } catch {
            isRecording = false
            throw error
        }
    }

    /// The hardware changed (AirPods, headphones), or a call that stopped the input has ended:
    /// carry on into the same files. A device can take a moment to appear, so it's tried a few times.
    public func restartInput() {
        guard session != nil, restarting == nil, !suspended else { return }
        restarting = Task { [weak self] in
            for _ in 0..<5 {
                guard !Task.isCancelled, let s = self?.session else { return }
                if (try? s.input.restart(s.deliver)) != nil { self?.restarting = nil; return }
                try? await Task.sleep(for: .milliseconds(300))
            }
            guard !Task.isCancelled else { return }
            self?.restarting = nil
            self?.onInputLost?()
        }
    }

    /// Stops, stores the audio (and its transcript, under the note), and removes the files.
    /// On a failure the files stay for recovery at the next launch. With `keepFiles` they stay
    /// until `removeFiles`, for a caller that still has to put the card in the note.
    public func stop(keepTranscript: Bool = true, keepFiles: Bool = false) async throws -> RecordingResult {
        guard let s = session else { throw RecorderError.notRecording }
        session = nil
        suspended = false
        restarting?.cancel()
        restarting = nil
        s.input.onChange = nil
        s.input.stop()
        let (m4a, live) = s.sink.close()
        let finished = await live?.finish()
        let transcript = keepTranscript ? finished : nil
        s.partials?.cancel()
        (isRecording, level) = (false, 0)

        let noteId = s.noteId
        if try await library.run({ try $0.isLocked(noteId) }) { throw RecorderError.noteLocked }
        let bytes = try Data(contentsOf: m4a)
        // For the note: one locked since Record (by sync) gets the file sealed.
        let hash = try await library.run { try $0.addMediaFor(noteId: noteId, bytes: bytes).hash }
        if let transcript {
            // A trashed note or a failed write: the queue transcribes it again later.
            try? await library.run { try $0.setMediaText(noteId: noteId, hash: hash, text: transcript) }
        }
        if !keepFiles { s.sink.remove() }
        return RecordingResult(hash: hash, transcript: transcript, title: s.title)
    }

    func removeFiles() {
        guard let inUse, let dataDir = library.dataDir else { return }
        Self.remove(Self.folder(dataDir).appending(path: inUse))
    }

    nonisolated static func remove(_ base: URL) {
        for ext in ["m4a", "caf", "note"] { try? FileManager.default.removeItem(at: base.appendingPathExtension(ext)) }
    }

    /// `source` (any format AVAudioFile reads) as AAC in M4A, mono, 64 kbps.
    nonisolated static func encode(_ source: URL, to m4a: URL) throws {
        let input = try AVAudioFile(forReading: source)
        let output = try AVAudioFile(forWriting: m4a, settings: m4aSettings(input.processingFormat.sampleRate),
                                     commonFormat: input.processingFormat.commonFormat, interleaved: input.processingFormat.isInterleaved)
        guard let b = AVAudioPCMBuffer(pcmFormat: input.processingFormat, frameCapacity: 65536) else { return }
        while input.framePosition < input.length {
            try input.read(into: b)
            if b.frameLength == 0 { break }
            try output.write(from: b)
        }
        output.close()
    }

    /// 64 kbps; less from a low-rate microphone (a Bluetooth headset), which AAC can't take at 64.
    nonisolated static func m4aSettings(_ rate: Double) -> [String: Any] {
        [AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: rate, AVNumberOfChannelsKey: 1, AVEncoderBitRateKey: min(64000, Int(rate) * 3)]
    }
}

/// The open files of one recording, written from the audio thread.
private final class Sink: @unchecked Sendable {
    private let lock = NSLock()
    private let base: URL
    private var m4a, backup: AVAudioFile?
    private var live: LiveTranscription?
    private var frames: AVAudioFramePosition = 0
    private var converter: AVAudioConverter?

    init(base: URL, format: AVAudioFormat, live: LiveTranscription?) throws {
        self.base = base
        self.live = live
        m4a = try AVAudioFile(forWriting: m4aURL, settings: Recorder.m4aSettings(format.sampleRate),
                                commonFormat: .pcmFormatFloat32, interleaved: false)
        // ponytail: 16-bit PCM at the input rate, about 350 MB an hour on disk while recording.
        backup = try AVAudioFile(forWriting: backupURL, settings: [
            AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: format.sampleRate, AVNumberOfChannelsKey: 1,
            AVLinearPCMBitDepthKey: 16, AVLinearPCMIsFloatKey: false,
        ], commonFormat: .pcmFormatFloat32, interleaved: false)
    }

    var m4aURL: URL { base.appendingPathExtension("m4a") }
    var backupURL: URL { base.appendingPathExtension("caf") }

    /// Loudness and seconds so far; nil once closed.
    func write(_ b: AVAudioPCMBuffer) -> (Float, TimeInterval)? {
        lock.lock()
        defer { lock.unlock() }
        guard let m4a, let backup else { return nil }
        var b = b
        // After a device change the rate can differ: the files keep the one they started with.
        let format = m4a.processingFormat
        if b.format.sampleRate != format.sampleRate {
            if converter?.inputFormat != b.format { converter = AVAudioConverter(from: b.format, to: format) }
            guard let converter, let out = convert(b, converter) else { return nil }
            b = out
        }
        // A full disk: what's written so far stays.
        try? m4a.write(from: b)
        try? backup.write(from: b)
        live?.append(b)
        frames += AVAudioFramePosition(b.frameLength)
        return (loudness(b), Double(frames) / b.format.sampleRate)
    }

    /// Finishes the files; returns the M4A and the transcription to finish.
    func close() -> (URL, LiveTranscription?) {
        lock.withLock {
            m4a?.close()
            backup?.close()
            (m4a, backup) = (nil, nil)
            defer { live = nil }
            return (m4aURL, live)
        }
    }

    func remove() { Recorder.remove(base) }
}

/// RMS on a −50…0 dB scale, as 0…1.
private func loudness(_ b: AVAudioPCMBuffer) -> Float {
    guard let d = b.floatChannelData, b.frameLength > 0 else { return 0 }
    var sum: Float = 0
    for i in 0..<Int(b.frameLength) { sum += d[0][i] * d[0][i] }
    let db = 10 * log10(max(sum / Float(b.frameLength), 1e-10))
    return min(1, max(0, (db + 50) / 50))
}
