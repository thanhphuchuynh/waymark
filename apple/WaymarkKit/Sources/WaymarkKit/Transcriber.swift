@preconcurrency import AVFoundation
import Foundation
import Speech

/// Whether recordings in a language can be transcribed on this device.
public enum Availability: Sendable, Equatable {
    case ready
    /// Apple can install the model (macOS / iOS 26): `Transcribers.download`.
    case needsDownload
    /// Never on this device; nothing is ever sent to a server instead.
    case unsupported
}

public enum TranscriptionError: Error { case unavailable }

/// Speech to text, on the device only.
public protocol Transcriber: Sendable {
    /// The user has allowed speech recognition. Never asks.
    var permitted: Bool { get }
    func available(language: String) async -> Availability
    /// Fed while recording; its partial text arrives on `partials`.
    func live(language: String) -> LiveTranscription
    func file(_ url: URL, language: String) async throws -> MediaTextRecord
}

extension Transcriber {
    public var permitted: Bool { SFSpeechRecognizer.authorizationStatus() == .authorized }
}

/// One recording being transcribed as it's made.
public protocol LiveTranscription: AnyObject, Sendable {
    /// The text so far, each time it changes.
    var partials: AsyncStream<String> { get }
    /// Called on the audio thread with each new buffer (yours to keep).
    func append(_ buffer: AVAudioPCMBuffer)
    /// No more audio: the whole transcript, nil if there was none.
    func finish() async -> MediaTextRecord?
}

public enum Transcribers {
    /// SpeechAnalyzer where the system has it, else SFSpeechRecognizer on the device.
    public static let system: any Transcriber = {
        if #available(macOS 26, iOS 26, *), SpeechTranscriber.isAvailable { return AnalyzerTranscriber() }
        return LegacyTranscriber()
    }()

    public static func available(language: String) async -> Availability { await system.available(language: language) }

    /// The languages to choose from, by name.
    public static func languages() async -> [String] {
        var found = SFSpeechRecognizer.supportedLocales().map { $0.identifier(.bcp47) }
        if #available(macOS 26, iOS 26, *), SpeechTranscriber.isAvailable {
            found = await SpeechTranscriber.supportedLocales.map { $0.identifier(.bcp47) }
        }
        return Set(found).sorted { RecordingSettings.name(of: $0) < RecordingSettings.name(of: $1) }
    }

    /// Asks for speech recognition (only from a Record or Transcribe button, never at launch).
    public static func requestPermission() async -> Bool {
        await withCheckedContinuation { c in SFSpeechRecognizer.requestAuthorization { c.resume(returning: $0 == .authorized) } }
    }

    /// Has the system install the model for `language` (macOS / iOS 26; earlier, nothing to do here).
    public static func download(language: String) async throws {
        guard #available(macOS 26, iOS 26, *), let locale = await SpeechTranscriber.supportedLocale(equivalentTo: Locale(identifier: language)) else { return }
        try await AssetInventory.assetInstallationRequest(supporting: [AnalyzerTranscriber.module(locale)])?.downloadAndInstall()
    }

    public static func unavailableMessage(language: String) -> String {
        "Transcription in \(RecordingSettings.name(of: language)) isn't available on this device"
    }
}

// MARK: Building transcripts

/// Text and word timings, put together piece by piece.
struct TranscriptBuilder {
    var text = ""
    var words: [Word] = []

    /// Appends `piece`, spoken from `start` to `end` seconds if known; a space goes between
    /// pieces that would otherwise run together.
    mutating func append(_ piece: String, start: Double?, end: Double?, separate: Bool = false) {
        if separate, let first = piece.first, !first.isWhitespace, let last = text.last, !last.isWhitespace { text += " " }
        let at = text.utf16.count
        text += piece
        let lead = piece.prefix(while: \.isWhitespace).utf16.count
        let word = piece.trimmingCharacters(in: .whitespacesAndNewlines).utf16.count
        guard let start, let end, word > 0 else { return }
        let from = UInt32(at + lead)
        words.append(Word(startMs: UInt32(max(0, start) * 1000), endMs: UInt32(max(0, end) * 1000), from: from, to: from + UInt32(word)))
    }

    func record(_ language: String) -> MediaTextRecord? {
        text.isEmpty ? nil : .transcript(language: language, text: text, words: words)
    }
}

/// Values handed from callbacks to `await`ers: the first `finish` wins.
private final class Outcome<T: Sendable>: @unchecked Sendable {
    let (stream, sink) = AsyncStream<T>.makeStream()
    func finish(_ v: T) { sink.yield(v); sink.finish() }
    func value(else fallback: T) async -> T {
        for await v in stream { return v }
        return fallback
    }
}

// MARK: SFSpeechRecognizer (macOS 15 / iOS 18)

public struct LegacyTranscriber: Transcriber {
    public init() {}

    private func recognizer(_ language: String) -> SFSpeechRecognizer? {
        guard let r = SFSpeechRecognizer(locale: Locale(identifier: language)), r.supportsOnDeviceRecognition else { return nil }
        return r
    }

    public func available(language: String) async -> Availability {
        // The model comes with the system's dictation languages: there's nothing to download from here.
        recognizer(language) == nil ? .unsupported : .ready
    }

    static func record(_ r: SFSpeechRecognitionResult, _ language: String) -> MediaTextRecord? {
        let t = r.bestTranscription
        guard !t.formattedString.isEmpty else { return nil }
        let words = t.segments.map { s in
            Word(startMs: UInt32(s.timestamp * 1000), endMs: UInt32((s.timestamp + s.duration) * 1000),
                 from: UInt32(s.substringRange.location), to: UInt32(s.substringRange.location + s.substringRange.length))
        }
        return .transcript(language: language, text: t.formattedString, words: words)
    }

    public func live(language: String) -> LiveTranscription { LegacyLive(recognizer(language), language) }

    public func file(_ url: URL, language: String) async throws -> MediaTextRecord {
        guard let r = recognizer(language) else { throw TranscriptionError.unavailable }
        let request = SFSpeechURLRecognitionRequest(url: url)
        request.requiresOnDeviceRecognition = true
        request.shouldReportPartialResults = false
        request.addsPunctuation = true
        let outcome = Outcome<Result<MediaTextRecord?, Error>>()
        let task = r.recognitionTask(with: request) { result, error in
            if let result, result.isFinal { outcome.finish(.success(Self.record(result, language))) }
            else if let error { outcome.finish(.failure(error)) }
        }
        let text = await outcome.value(else: .success(nil))
        withExtendedLifetime(task) {}
        // Nothing said: an empty transcript, so it isn't tried again.
        return try text.get() ?? .transcript(language: language, text: "", words: [])
    }
}

// ponytail: one recognition task for the whole recording; if long silences end it early on some
// systems, restart a task per stretch of speech and join them with TranscriptBuilder.
private final class LegacyLive: LiveTranscription, @unchecked Sendable {
    let partials: AsyncStream<String>
    private let partialSink: AsyncStream<String>.Continuation
    private let request = SFSpeechAudioBufferRecognitionRequest()
    private var task: SFSpeechRecognitionTask?
    private let outcome = Outcome<MediaTextRecord?>()
    private let lock = NSLock()
    private var latest: MediaTextRecord?

    init(_ recognizer: SFSpeechRecognizer?, _ language: String) {
        (partials, partialSink) = AsyncStream.makeStream(bufferingPolicy: .bufferingNewest(1))
        guard let recognizer else { partialSink.finish(); outcome.finish(nil); return }
        request.requiresOnDeviceRecognition = true
        request.shouldReportPartialResults = true
        request.addsPunctuation = true
        task = recognizer.recognitionTask(with: request) { [weak self] result, error in
            guard let self else { return }
            if let result {
                let r = LegacyTranscriber.record(result, language)
                self.lock.withLock { self.latest = r }
                self.partialSink.yield(result.bestTranscription.formattedString)
                if result.isFinal { self.done(r) }
            } else if error != nil {
                self.done(self.lock.withLock { self.latest })
            }
        }
    }

    private func done(_ r: MediaTextRecord?) {
        partialSink.finish()
        outcome.finish(r)
    }

    func append(_ buffer: AVAudioPCMBuffer) { request.append(buffer) }

    func finish() async -> MediaTextRecord? {
        request.endAudio()
        return await outcome.value(else: lock.withLock { latest })
    }
}

// MARK: SpeechAnalyzer (macOS / iOS 26)

@available(macOS 26, iOS 26, *)
public struct AnalyzerTranscriber: Transcriber {
    public init() {}

    static func module(_ locale: Locale) -> SpeechTranscriber {
        SpeechTranscriber(locale: locale, transcriptionOptions: [], reportingOptions: [.volatileResults], attributeOptions: [.audioTimeRange])
    }

    public func available(language: String) async -> Availability {
        guard let locale = await SpeechTranscriber.supportedLocale(equivalentTo: Locale(identifier: language)) else { return .unsupported }
        let installed = await SpeechTranscriber.installedLocales.map { $0.identifier(.bcp47) }
        return installed.contains(locale.identifier(.bcp47)) ? .ready : .needsDownload
    }

    /// The transcriber for `language` if its model is installed.
    static func ready(_ language: String) async -> SpeechTranscriber? {
        guard await AnalyzerTranscriber().available(language: language) == .ready,
              let locale = await SpeechTranscriber.supportedLocale(equivalentTo: Locale(identifier: language)) else { return nil }
        return module(locale)
    }

    /// Collects `module`'s results until the analyser finishes: final ones kept, the volatile tail replaced.
    static func collect(_ module: SpeechTranscriber, _ language: String, partial: (@Sendable (String) -> Void)? = nil) async -> MediaTextRecord? {
        var done = TranscriptBuilder()
        do {
            for try await r in module.results {
                if r.isFinal {
                    for run in r.text.runs {
                        let range = run.audioTimeRange
                        done.append(String(r.text[run.range].characters), start: range?.start.seconds, end: range?.end.seconds,
                                    separate: run.range.lowerBound == r.text.startIndex)
                    }
                    partial?(done.text)
                } else if let partial {
                    var shown = done
                    shown.append(String(r.text.characters), start: nil, end: nil, separate: true)
                    partial(shown.text)
                }
            }
        } catch {}
        return done.record(language)
    }

    public func live(language: String) -> LiveTranscription { AnalyzerLive(language) }

    public func file(_ url: URL, language: String) async throws -> MediaTextRecord {
        guard let module = await Self.ready(language) else { throw TranscriptionError.unavailable }
        let file = try AVAudioFile(forReading: url)
        let analyzer = SpeechAnalyzer(modules: [module])
        async let text = Self.collect(module, language)
        if let end = try await analyzer.analyzeSequence(from: file) {
            try await analyzer.finalizeAndFinish(through: end)
        } else {
            await analyzer.cancelAndFinishNow()
        }
        return await text ?? .transcript(language: language, text: "", words: [])
    }
}

@available(macOS 26, iOS 26, *)
private final class AnalyzerLive: LiveTranscription, @unchecked Sendable {
    let partials: AsyncStream<String>
    private let audio: AsyncStream<AVAudioPCMBuffer>.Continuation
    private let result: Task<MediaTextRecord?, Never>

    init(_ language: String) {
        let (partials, partialSink) = AsyncStream<String>.makeStream(bufferingPolicy: .bufferingNewest(1))
        let (buffers, audio) = AsyncStream<AVAudioPCMBuffer>.makeStream()
        self.partials = partials
        self.audio = audio
        nonisolated(unsafe) let buffers_ = buffers
        result = Task {
            defer { partialSink.finish() }
            guard let module = await AnalyzerTranscriber.ready(language) else { return nil }
            let analyzer = SpeechAnalyzer(modules: [module])
            let (input, inputSink) = AsyncStream<AnalyzerInput>.makeStream()
            async let text = AnalyzerTranscriber.collect(module, language) { partialSink.yield($0) }
            do {
                let format = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: [module])
                try await analyzer.start(inputSequence: input)
                var converter: AVAudioConverter?
                for await b in buffers_ {
                    guard let format, b.format != format else { inputSink.yield(AnalyzerInput(buffer: b)); continue }
                    if converter == nil { converter = AVAudioConverter(from: b.format, to: format) }
                    if let c = converter, let out = convert(b, c) { inputSink.yield(AnalyzerInput(buffer: out)) }
                }
                inputSink.finish()
                try await analyzer.finalizeAndFinishThroughEndOfInput()
            } catch {
                inputSink.finish()
                await analyzer.cancelAndFinishNow()
            }
            return await text
        }
    }

    func append(_ buffer: AVAudioPCMBuffer) { audio.yield(buffer) }

    func finish() async -> MediaTextRecord? {
        audio.finish()
        return await result.value
    }
}

/// `buffer` in `converter`'s output format.
private func convert(_ buffer: AVAudioPCMBuffer, _ converter: AVAudioConverter) -> AVAudioPCMBuffer? {
    let ratio = converter.outputFormat.sampleRate / converter.inputFormat.sampleRate
    guard let out = AVAudioPCMBuffer(pcmFormat: converter.outputFormat,
                                     frameCapacity: AVAudioFrameCount((Double(buffer.frameLength) * ratio).rounded(.up)) + 16) else { return nil }
    nonisolated(unsafe) var fed = false
    var error: NSError?
    converter.convert(to: out, error: &error) { _, status in
        if fed { status.pointee = .noDataNow; return nil }
        fed = true
        status.pointee = .haveData
        return buffer
    }
    return error == nil ? out : nil
}

// MARK: Tests and the -fakeRecorder launch argument

/// Returns `text` for any audio, without speech services.
public struct FakeTranscriber: Transcriber {
    public var text: String
    public var availability: Availability
    public var permitted: Bool

    public init(text: String = "hello world", availability: Availability = .ready, permitted: Bool = true) {
        self.text = text
        self.availability = availability
        self.permitted = permitted
    }

    public func available(language: String) async -> Availability { availability }

    /// Half a second a word.
    func record(_ language: String) -> MediaTextRecord {
        var b = TranscriptBuilder()
        for (i, w) in text.split(separator: " ").enumerated() {
            b.append(String(w), start: Double(i) / 2, end: Double(i + 1) / 2, separate: true)
        }
        return .transcript(language: language, text: b.text, words: b.words)
    }

    public func live(language: String) -> LiveTranscription { FakeLive(availability == .ready ? record(language) : nil, text) }

    public func file(_ url: URL, language: String) async throws -> MediaTextRecord {
        guard availability == .ready else { throw TranscriptionError.unavailable }
        return record(language)
    }
}

private final class FakeLive: LiveTranscription, @unchecked Sendable {
    let partials: AsyncStream<String>
    private let sink: AsyncStream<String>.Continuation
    private let result: MediaTextRecord?
    private let text: String

    init(_ result: MediaTextRecord?, _ text: String) {
        (partials, sink) = AsyncStream.makeStream(bufferingPolicy: .bufferingNewest(1))
        self.result = result
        self.text = text
    }

    func append(_ buffer: AVAudioPCMBuffer) { if result != nil { sink.yield(text) } }

    func finish() async -> MediaTextRecord? {
        sink.finish()
        return result
    }
}
