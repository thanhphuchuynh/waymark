import AVFoundation
import Foundation
import Speech
import Testing
@testable import WaymarkKit

private func inProgress(_ dir: URL) throws -> URL {
    let d = dir.appending(path: "recordings-in-progress")
    try FileManager.default.createDirectory(at: d, withIntermediateDirectories: true)
    return d
}

/// A second of tone written to `url` in the file type its extension names.
private func tone(_ url: URL, settings: [String: Any]) throws {
    let format = try #require(AVAudioFormat(standardFormatWithSampleRate: 16000, channels: 1))
    let f = try AVAudioFile(forWriting: url, settings: settings, commonFormat: .pcmFormatFloat32, interleaved: false)
    let b = try #require(AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 16000))
    b.frameLength = 16000
    for i in 0..<16000 { b.floatChannelData![0][i] = sin(Float(i) * 0.1) * 0.3 }
    try f.write(from: b)
}

@MainActor
private func record(_ lib: Library, _ transcriber: FakeTranscriber) async throws -> (id: String, result: RecordingResult) {
    let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    let r = Recorder(library: lib, transcriber: transcriber, input: { ToneInput() })
    try await r.start(noteId: id, language: "en-US")
    // Real time, so wait for the sound rather than the clock (the suite runs in parallel).
    for _ in 0..<100 where r.elapsed < 0.3 { try await Task.sleep(for: .milliseconds(50)) }
    #expect(r.elapsed >= 0.3 && r.isRecording)
    let result = try await r.stop()
    #expect(result.title.hasPrefix("Recording "))
    // Added to the media store, and nothing left in progress.
    let bytes = try await lib.run { try $0.media(hash: result.hash).bytes }
    #expect(try #require(AudioPlayer.length(of: bytes)) > 0.2)
    let dir = try inProgress(try #require(lib.dataDir))
    #expect(try FileManager.default.contentsOfDirectory(atPath: dir.path).isEmpty)
    return (id, result)
}

@MainActor @Test func stopAddsAudioAndTranscript() async throws {
    let lib = await openLibrary()
    let (id, result) = try await record(lib, FakeTranscriber(text: "hello world"))
    guard case .transcript(let lang, let text, let words) = try #require(result.transcript) else { Issue.record("no transcript"); return }
    #expect(lang == "en-US" && text == "hello world" && words.count == 2)
    #expect(try await lib.run { try $0.mediaText(noteId: id, hash: result.hash) } == result.transcript)
}

@MainActor @Test func unsupportedLanguageSavesAudioOnly() async throws {
    let lib = await openLibrary()
    let (id, result) = try await record(lib, FakeTranscriber(availability: .unsupported))
    #expect(result.transcript == nil)
    #expect(try await lib.run { try $0.mediaText(noteId: id, hash: result.hash) } == nil)
    let name = try #require(Locale.current.localizedString(forIdentifier: "en-US"))
    #expect(Transcribers.unavailableMessage(language: "en-US") == "Transcription in \(name) isn't available on this device")
}

@MainActor @Test func leftoverFileIsRecovered() async throws {
    let dir = tempVault()
    let rec = try inProgress(dir)
    // Stopped cleanly but never added (the add failed): the M4A is whole.
    try tone(rec.appending(path: "a.m4a"), settings: Recorder.m4aSettings(16000))
    // Crashed: the M4A was never finished, the PCM copy beside it was.
    try Data("\0\0\0\u{1C}ftypM4A ".utf8).write(to: rec.appending(path: "b.m4a"))
    try tone(rec.appending(path: "b.caf"), settings: [AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: 16000,
                                                       AVNumberOfChannelsKey: 1, AVLinearPCMBitDepthKey: 16])

    let lib = await openLibrary(dir)
    let recovered = lib.allNotes.filter { $0.meta.title.hasPrefix("Recovered recording ") }
    #expect(recovered.count == 2)
    for n in recovered {
        #expect(n.meta.notebookId == nil)   // Inbox
        let text = try await body(lib, n.meta.id)
        let hash = try #require(text.firstMatch(of: /wm-audio:\/\/([0-9a-f]{64})/)?.1)
        #expect(text.hasPrefix("![\(n.meta.title)](wm-audio://"))
        let bytes = try await lib.run { try $0.media(hash: String(hash)).bytes }
        #expect(abs(try #require(AudioPlayer.length(of: bytes)) - 1) < 0.2)
    }
    #expect(try FileManager.default.contentsOfDirectory(atPath: rec.path).isEmpty)
}

/// A file that won't open (here unreadable, as under file protection) is kept for the next
/// launch; only a recording that opened and holds no sound is removed.
@MainActor @Test func unreadableLeftoverIsKept() async throws {
    let dir = tempVault()
    let rec = try inProgress(dir)
    let pcm: [String: Any] = [AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: 16000,
                              AVNumberOfChannelsKey: 1, AVLinearPCMBitDepthKey: 16]
    let locked = [rec.appending(path: "a.m4a"), rec.appending(path: "b.caf")]
    try tone(locked[0], settings: Recorder.m4aSettings(16000))
    try Data("\0\0\0\u{1C}ftypM4A ".utf8).write(to: rec.appending(path: "b.m4a"))
    try tone(locked[1], settings: pcm)
    // Crashed before any sound: an unfinished M4A and an empty PCM copy.
    try Data("\0\0\0\u{1C}ftypM4A ".utf8).write(to: rec.appending(path: "c.m4a"))
    _ = try AVAudioFile(forWriting: rec.appending(path: "c.caf"), settings: pcm)
    for f in locked { try FileManager.default.setAttributes([.posixPermissions: 0], ofItemAtPath: f.path) }
    defer { for f in locked { try? FileManager.default.setAttributes([.posixPermissions: 0o644], ofItemAtPath: f.path) } }

    let lib = await openLibrary(dir)
    #expect(lib.allNotes.allSatisfy { !$0.meta.title.hasPrefix("Recovered recording ") })
    #expect(Set(try FileManager.default.contentsOfDirectory(atPath: rec.path)) == ["a.m4a", "b.m4a", "b.caf"])
}

/// A note referencing a WAV, as a dropped file leaves it.
@MainActor
private func noteWithAudio(_ lib: Library) async throws -> (id: String, hash: String) {
    let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    let data = wav(seconds: 0.5)
    let hash = try await lib.run { try $0.addMedia(bytes: data).hash }
    await b.edit(text: "![talk](wm-audio://\(hash))\n")
    return (id, hash)
}

@MainActor @Test func queueTranscribesDroppedAudioWhenAllowed() async throws {
    let lib = await openLibrary()
    let (id, hash) = try await noteWithAudio(lib)
    let q = MediaTextQueue(library: lib, transcriber: FakeTranscriber(text: "dropped words"))
    await q.backfill()
    await q.idle()
    guard case .transcript(_, let text, _) = try await lib.run({ try $0.mediaText(noteId: id, hash: hash) }) else {
        Issue.record("no transcript"); return
    }
    #expect(text == "dropped words")
}

@MainActor @Test func queueWaitsWithoutPermission() async throws {
    let lib = await openLibrary()
    let (id, hash) = try await noteWithAudio(lib)
    let q = MediaTextQueue(library: lib, transcriber: FakeTranscriber(permitted: false))
    await q.enqueue(noteId: id, hash: hash, kind: .audio)
    await q.backfill()
    await q.idle()
    #expect(try await lib.run { try $0.mediaText(noteId: id, hash: hash) } == nil)
    // Still missing, so a later backfill (once allowed) picks it up.
    #expect(try await lib.run { try $0.missingMediaText() }.contains { $0.hash == hash })
}

/// Records whether the file the queue hands over has an audio track as AVAsset (and so
/// SFSpeechURLRecognitionRequest) reads it.
private final class TrackCheck: Transcriber, @unchecked Sendable {
    let lock = NSLock()
    var tracks: [Int] = []
    let availability: Availability
    init(_ availability: Availability = .ready) { self.availability = availability }
    var permitted: Bool { true }
    func available(language: String) async -> Availability { availability }
    func live(language: String) -> LiveTranscription { FakeTranscriber().live(language: language) }
    func file(_ url: URL, language: String) async throws -> MediaTextRecord {
        let n = (try? await AVURLAsset(url: url).loadTracks(withMediaType: .audio).count) ?? 0
        lock.withLock { tracks.append(n) }
        return .transcript(language: language, text: "x", words: [])
    }
}

@MainActor @Test func queueHandsOverAReadableFile() async throws {
    let lib = await openLibrary()
    let b = Browser(library: lib)
    await b.createNote()
    let m4a = FileManager.default.temporaryDirectory.appending(path: "q-\(UUID().uuidString).m4a")
    defer { try? FileManager.default.removeItem(at: m4a) }
    try tone(m4a, settings: Recorder.m4aSettings(16000))
    var text = ""
    for data in [try Data(contentsOf: m4a), wav(seconds: 0.5)] {
        let hash = try await lib.run { try $0.addMedia(bytes: data).hash }
        text += "![](wm-audio://\(hash))\n"
    }
    await b.edit(text: text)
    let check = TrackCheck()
    let q = MediaTextQueue(library: lib, transcriber: check)
    await q.backfill()
    await q.idle()
    #expect(check.lock.withLock { check.tracks } == [1, 1])
}

/// Allowed, but the language isn't ready: the recording is skipped before it's decrypted.
@MainActor @Test func queueSkipsAudioWhenLanguageIsNotReady() async throws {
    let lib = await openLibrary()
    let (id, hash) = try await noteWithAudio(lib)
    let check = TrackCheck(.needsDownload)
    let q = MediaTextQueue(library: lib, transcriber: check)
    await q.backfill()
    await q.idle()
    #expect(check.lock.withLock { check.tracks }.isEmpty)
    #expect(try await lib.run { try $0.mediaText(noteId: id, hash: hash) } == nil)
}

/// Raw ADTS AAC (Apple Notes' public.aac-audio) is read whole, not as a few frames of "MP3".
@Test func adtsAudioKeepsEveryFrame() throws {
    let dir = FileManager.default.temporaryDirectory.appending(path: "adts-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: dir) }
    let source = dir.appending(path: "source.aac")   // AVAudioFile writes ADTS for .aac
    try tone(source, settings: Recorder.m4aSettings(16000))
    let bytes = try Data(contentsOf: source)
    let whole = try AVAudioFile(forReading: source).length
    #expect(bytes[0] == 0xFF && bytes[1] & 0xF6 == 0xF0, "an ADTS sync word")
    let ext = audioExtension(bytes)
    #expect(ext == "aac")
    let named = dir.appending(path: "queued.\(ext)")
    try bytes.write(to: named)
    #expect(try AVAudioFile(forReading: named).length == whole)
    #expect(audioExtension(Data([0xFF, 0xFB, 0x90, 0, 0, 0, 0, 0, 0, 0, 0, 0])) == "mp3")   // MPEG-1 layer III
    #expect(audioExtension(Data("ID3".utf8) + Data(count: 9)) == "mp3")
}

/// Real on-device speech: only where it's allowed and installed, never prompting.
private let onDeviceSpeech = SFSpeechRecognizer.authorizationStatus() == .authorized
    && SFSpeechRecognizer(locale: Locale(identifier: "en-US"))?.supportsOnDeviceRecognition == true

@Test(.enabled(if: onDeviceSpeech, "on-device speech recognition isn't allowed or installed here"))
func realSpeechReturnsText() async throws {
    let url = FileManager.default.temporaryDirectory.appending(path: "speech-\(UUID().uuidString).caf")
    defer { try? FileManager.default.removeItem(at: url) }
    try await synthesize("hello world", to: url)
    guard case .transcript(_, let text, let words) = try await LegacyTranscriber().file(url, language: "en-US") else {
        Issue.record("no transcript"); return
    }
    #expect(!text.isEmpty && !words.isEmpty)
}

/// SpeechAnalyzer needs no permission, only the installed model (never downloaded by a test).
@Test func realSpeechOnAnalyzer() async throws {
    guard #available(macOS 26, iOS 26, *), SpeechTranscriber.isAvailable,
          await AnalyzerTranscriber().available(language: "en-US") == .ready else { return }
    let url = FileManager.default.temporaryDirectory.appending(path: "speech-\(UUID().uuidString).caf")
    defer { try? FileManager.default.removeItem(at: url) }
    try await synthesize("hello world", to: url)
    guard case .transcript(_, let text, let words) = try await AnalyzerTranscriber().file(url, language: "en-US") else {
        Issue.record("no transcript"); return
    }
    #expect(text.lowercased().contains("hello") && !words.isEmpty)
    // The same audio as it would come from the microphone.
    let live = AnalyzerTranscriber().live(language: "en-US")
    let f = try AVAudioFile(forReading: url)
    while f.framePosition < f.length {
        let b = try #require(AVAudioPCMBuffer(pcmFormat: f.processingFormat, frameCapacity: 4800))
        try f.read(into: b)
        live.append(b)
    }
    guard case .transcript(_, let heard, _) = await live.finish() else { Issue.record("no live transcript"); return }
    #expect(heard.lowercased().contains("hello"))
}

private func synthesize(_ text: String, to url: URL) async throws {
    let synth = AVSpeechSynthesizer()
    let utterance = AVSpeechUtterance(string: text)
    utterance.voice = AVSpeechSynthesisVoice(language: "en-US")
    nonisolated(unsafe) var file: AVAudioFile?
    await withCheckedContinuation { (done: CheckedContinuation<Void, Never>) in
        nonisolated(unsafe) var finished = false
        synth.write(utterance) { buffer in
            guard let pcm = buffer as? AVAudioPCMBuffer, pcm.frameLength > 0 else {
                if !finished { finished = true; done.resume() }
                return
            }
            if file == nil { file = try? AVAudioFile(forWriting: url, settings: pcm.format.settings, commonFormat: pcm.format.commonFormat, interleaved: pcm.format.isInterleaved) }
            try? file?.write(from: pcm)
        }
    }
    file = nil   // closes it
    _ = synth
}
