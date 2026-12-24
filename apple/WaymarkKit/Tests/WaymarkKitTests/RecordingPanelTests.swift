import AVFoundation
import Foundation
import Testing
@testable import WaymarkKit

private let ref = "![R](wm-audio://ab)"

private func applied(_ p: CardPosition, _ body: String) -> String {
    let e = p.edit(in: body, reference: ref)
    return (body as NSString).replacingCharacters(in: NSRange(location: Int(e.from), length: Int(e.to - e.from)), with: e.insert)
}

@Test func cardLandsWhereRecordWasPressed() {
    var p = CardPosition(offset: 4, text: "one\ntwo\n")   // the start of "two"
    p.typed(from: "one\ntwo\n", to: "zero\none\ntwo\n")    // above: moves along
    #expect(p.offset == 9)
    p.typed(from: "zero\none\ntwo\n", to: "zero\none\ntwo\nthree") // below: stays
    #expect(p.offset == 9)
    #expect(applied(p, "zero\none\ntwo\nthree") == "zero\none\n\(ref)\ntwo\nthree")

    // Mid-line: after that line, never splitting it.
    #expect(applied(CardPosition(offset: 1, text: "one\ntwo"), "one\ntwo") == "one\n\(ref)\ntwo")
    // Inside a code block: after it.
    let code = "```\nx\n```\ny"
    #expect(applied(CardPosition(offset: 4, text: code), code) == "```\nx\n```\n\(ref)\ny")

    // A sync change (the body isn't what was typed): a new line at the end.
    #expect(applied(p, "from sync") == "from sync\n\(ref)\n")
    // Typing after an unseen change can't be followed either.
    p.typed(from: "from sync", to: "from sync!")
    #expect(applied(p, "from sync!") == "from sync!\n\(ref)\n")
    var q = CardPosition(offset: 0, text: "a\n")
    q.lost()
    #expect(applied(q, "a\n") == "a\n\(ref)\n")
}

@Test func currentWordAtTime() {
    var b = TranscriptBuilder()
    for (i, w) in ["One.", "two", "three"].enumerated() { b.append(w, start: Double(i), end: Double(i) + 0.8, separate: true) }
    #expect(wordIndex(at: 0, in: b.words) == 0)
    #expect(wordIndex(at: 1.4, in: b.words) == 1)
    #expect(wordIndex(at: 60, in: b.words) == 2)
    #expect(wordIndex(at: 0, in: []) == nil)
    #expect(transcriptLines(b.text, b.words) == [0..<1, 1..<3])
}

/// Each line's text is built once; a tick rebuilds only the line holding the spoken word.
@Test func onlyTheSpokenLineChanges() {
    var b = TranscriptBuilder()
    for (i, w) in ["One.", "two", "three"].enumerated() { b.append(w, start: Double(i), end: Double(i) + 0.8, separate: true) }
    let t = TranscriptLayout(b.text, b.words)
    #expect(t.lines == [0..<1, 1..<3])
    #expect(t.line(of: 2) == 1 && t.line(of: nil) == nil)
    #expect(t.text(0, current: 2) == t.texts[0])
    #expect(t.text(1, current: 2) != t.texts[1])
    #expect(t.text(1, current: 2) == transcriptLine(1..<3, b.text, b.words, current: 2))
    #expect(t.texts[1] == transcriptLine(1..<3, b.text, b.words, current: nil))
}

@MainActor @Test func seekToWordSetsTime() async {
    let data = wav(seconds: 3)
    let player = AudioPlayer { _ in data }
    await player.seek(hash: "a", to: 1.5)   // not loaded yet: loads, stays paused
    #expect(player.current == "a" && player.playing == nil && abs(player.currentTime - 1.5) < 0.01)
    player.skip(15)
    #expect(player.currentTime <= 3)
    player.skip(-15)
    #expect(player.currentTime == 0)
    player.stop()
}

@MainActor private func model(_ lib: Library, _ input: @escaping () -> AudioInput, _ t: FakeTranscriber = FakeTranscriber()) -> RecordingModel {
    lib.transcriber = t
    return RecordingModel(library: lib, input: input, microphoneAllowed: { true })
}

/// Delivers only what `speak` says; `change` is the hardware changing under it.
private final class FakeInput: AudioInput, @unchecked Sendable {
    var onChange: (@Sendable () -> Void)?
    var gone = false
    private(set) var starts = 0
    private var rate = 48000.0
    private var deliver: (@Sendable (AVAudioPCMBuffer) -> Void)?

    func format() throws -> AVAudioFormat { AVAudioFormat(standardFormatWithSampleRate: rate, channels: 1)! }
    func start(_ deliver: @escaping @Sendable (AVAudioPCMBuffer) -> Void) throws {
        if gone { throw RecorderError.noMicrophone }
        starts += 1
        self.deliver = deliver
    }
    func stop() { deliver = nil }

    func change(rate: Double) {
        (deliver, self.rate) = (nil, rate)
        onChange?()
    }

    func speak(seconds: Double) throws {
        let n = AVAudioFrameCount(rate * seconds)
        let b = try #require(AVAudioPCMBuffer(pcmFormat: try format(), frameCapacity: n))
        b.frameLength = n
        for i in 0..<Int(n) { b.floatChannelData![0][i] = sin(Float(i) * 0.05) * 0.2 }
        deliver?(b)
    }
}

@MainActor private func until(_ done: () -> Bool) async throws {
    for _ in 0..<200 where !done() { try await Task.sleep(for: .milliseconds(25)) }
}

private func length(_ lib: Library, _ hash: String) async throws -> TimeInterval {
    let bytes = try await lib.run { try $0.media(hash: hash).bytes }
    return try #require(AudioPlayer.length(of: bytes))
}

@MainActor @Test func recordingCarriesOnAfterAConfigurationChange() async throws {
    let lib = await openLibrary()
    let input = FakeInput()
    let r = Recorder(library: lib, transcriber: FakeTranscriber(), input: { input })
    try await r.start(noteId: "x", language: "en-US")
    try input.speak(seconds: 1)
    input.change(rate: 16000)   // AirPods switching to their headset profile
    try await until { input.starts == 2 }
    try input.speak(seconds: 1)
    #expect(r.isRecording && input.starts == 2)
    let result = try await r.stop()
    let seconds = try await length(lib, result.hash)
    #expect(abs(seconds - 2) < 0.15, "\(seconds)")
}

@MainActor @Test func lostInputStopsKeepsAudioAndSaysSo() async throws {
    let lib = await openLibrary()
    let input = FakeInput()
    let m = model(lib, { input })
    lib.recorder = m
    var told: [String] = []
    m.onStoppedUnexpectedly = { told.append($0) }
    let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    await m.start(noteId: id, at: 0, in: "")
    try input.speak(seconds: 1)
    input.gone = true
    input.change(rate: 48000)
    try await until { m.state == .idle && m.error != nil }
    #expect(m.state == .idle)
    #expect(m.error?.hasPrefix("Recording stopped") == true, "\(m.error ?? "nil")")
    #expect(told.count == 1)
    let text = try await body(lib, id)
    let hash = try #require(text.firstMatch(of: /wm-audio:\/\/([0-9a-f]{64})/)?.1, "\(text)")
    let seconds = try await length(lib, String(hash))
    #expect(abs(seconds - 1) < 0.15, "\(seconds)")
}

/// No microphone is touched: the engine's input node is never asked for.
@Test func microphoneWatchesOnlyItsOwnEngine() {
    let input = MicrophoneInput()
    nonisolated(unsafe) var changes = 0
    input.onChange = { changes += 1 }
    NotificationCenter.default.post(name: .AVAudioEngineConfigurationChange, object: AVAudioEngine())
    #expect(changes == 0)
    NotificationCenter.default.post(name: .AVAudioEngineConfigurationChange, object: input.engine)
    #expect(changes == 1)
    input.onChange = nil
}

@MainActor @Test func stopInsertsCardWhereRecordWasPressed() async throws {
    let lib = await openLibrary()
    let m = model(lib, { ToneInput() })
    lib.recorder = m
    let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    await b.edit(text: "one\ntwo\n")
    await m.start(noteId: id, at: 4, in: "one\ntwo\n")
    #expect(m.state == .recording)
    await b.edit(text: "zero\none\ntwo\n")
    for _ in 0..<100 where m.recorder.elapsed < 0.3 { try await Task.sleep(for: .milliseconds(50)) }
    await m.stop()
    #expect(m.state == .idle && m.error == nil)
    let text = try await body(lib, id)
    #expect(text.wholeMatch(of: /zero\none\n!\[Recording [^\]]*\]\(wm-audio:\/\/[0-9a-f]{64}\)\ntwo\n/) != nil, "\(text)")
    #expect(b.pendingReload?.text == text)
}

@MainActor @Test func downloadIsOfferedBeforeRecording() async throws {
    let lib = await openLibrary()
    let m = model(lib, { ToneInput() }, FakeTranscriber(availability: .needsDownload))
    await m.start(noteId: "x", at: 0, in: "")
    #expect(m.state == .offerDownload && !m.recorder.isRecording)
    m.cancel()
    #expect(m.state == .idle)
}

/// A call ended and the system says to carry on: the same recording goes on.
@MainActor @Test func resumeAfterACallKeepsOneRecording() async throws {
    let lib = await openLibrary()
    let input = FakeInput()
    let r = Recorder(library: lib, transcriber: FakeTranscriber(), input: { input })
    try await r.start(noteId: "x", language: "en-US")
    try input.speak(seconds: 1)
    input.stop()   // the system stopped the engine for the call
    r.restartInput()
    try await until { input.starts == 2 }
    try input.speak(seconds: 1)
    let result = try await r.stop()
    let seconds = try await length(lib, result.hash)
    #expect(abs(seconds - 2) < 0.15, "\(seconds)")
}

/// A call that doesn't hand the microphone back: stopped, saved, and the reason shown.
@MainActor @Test func interruptionStopsKeepsAudioAndSaysWhy() async throws {
    let lib = await openLibrary()
    let input = FakeInput()
    let m = model(lib, { input })
    lib.recorder = m
    var told: [String] = []
    m.onStoppedUnexpectedly = { told.append($0) }
    let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    await m.start(noteId: id, at: 0, in: "")
    try input.speak(seconds: 1)
    await m.interrupt("Recording stopped: a call.")
    #expect(m.state == .idle && m.error == "Recording stopped: a call." && told == ["Recording stopped: a call."])
    let text = try await body(lib, id)
    #expect(text.contains("wm-audio://"), "\(text)")
}

/// During a call the hardware changes and can't be had: no restarts, no "disconnected" stop.
/// When the call ends and the system says to carry on, the same recording goes on.
@MainActor @Test func aCallHoldsOffRestartsUntilItEnds() async throws {
    let lib = await openLibrary()
    let input = FakeInput()
    let m = model(lib, { input })
    lib.recorder = m
    await m.start(noteId: "x", at: 0, in: "")
    try input.speak(seconds: 1)
    await m.interruption(began: true)
    input.gone = true   // the call holds the microphone
    input.change(rate: 16000)
    try await Task.sleep(for: .seconds(2))   // longer than the restart's retries
    #expect(m.state == .recording && m.error == nil && input.starts == 1)
    input.gone = false
    await m.interruption(began: false, resume: true)
    try await until { input.starts == 2 }
    try input.speak(seconds: 1)
    let result = try await m.recorder.stop()
    let seconds = try await length(lib, result.hash)
    #expect(abs(seconds - 2) < 0.15, "\(seconds)")
}

/// A call that doesn't hand the microphone back: stopped and saved, with the reason.
@MainActor @Test func aCallWithoutResumeStopsAndSaysSo() async throws {
    let lib = await openLibrary()
    let m = model(lib, { FakeInput() })
    lib.recorder = m
    let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    await m.start(noteId: id, at: 0, in: "")
    await m.interruption(began: true)
    await m.interruption(began: false, resume: false)
    #expect(m.state == .idle && m.error == RecordingModel.stoppedByCall)
    #expect(try await body(lib, id).contains("wm-audio://"))
}

/// Playing would take the iPhone's audio session from the microphone: not while recording.
@MainActor @Test func noPlaybackWhileRecording() async throws {
    let lib = await openLibrary()
    let m = model(lib, { ToneInput() })
    lib.recorder = m
    let data = wav(seconds: 2)
    let hash = try await lib.run { try $0.addMedia(bytes: data).hash }
    await m.start(noteId: "x", at: 0, in: "")
    #expect(m.state == .recording)
    await lib.audio.toggle(hash: hash)
    #expect(lib.audio.playing == nil)
    _ = try await m.recorder.stop()
}
