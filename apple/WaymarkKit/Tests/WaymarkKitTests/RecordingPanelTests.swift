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

@MainActor private func model(_ lib: Library, _ center: NotificationCenter, _ t: FakeTranscriber = FakeTranscriber()) -> RecordingModel {
    lib.transcriber = t
    return RecordingModel(library: lib, input: { ToneInput() }, microphoneAllowed: { true }, center: center)
}

@MainActor private func wait(_ m: RecordingModel) async throws {
    for _ in 0..<100 where m.recorder.elapsed < 0.3 { try await Task.sleep(for: .milliseconds(50)) }
}

@MainActor @Test func stopInsertsCardAndAnInterruptionStops() async throws {
    let lib = await openLibrary()
    let center = NotificationCenter()
    let m = model(lib, center)
    lib.recorder = m
    let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    await b.edit(text: "one\ntwo\n")
    await m.start(noteId: id, at: 4, in: "one\ntwo\n")
    #expect(m.state == .recording)
    await b.edit(text: "zero\none\ntwo\n")
    try await wait(m)
    center.post(name: .AVAudioEngineConfigurationChange, object: nil)   // the microphone went away
    for _ in 0..<100 where m.state != .idle { try await Task.sleep(for: .milliseconds(50)) }
    #expect(m.state == .idle)
    let text = try await body(lib, id)
    #expect(text.wholeMatch(of: /zero\none\n!\[Recording [^\]]*\]\(wm-audio:\/\/[0-9a-f]{64}\)\ntwo\n/) != nil, "\(text)")
    #expect(b.pendingReload?.text == text)
}

@MainActor @Test func downloadIsOfferedBeforeRecording() async throws {
    let lib = await openLibrary()
    let m = model(lib, NotificationCenter(), FakeTranscriber(availability: .needsDownload))
    await m.start(noteId: "x", at: 0, in: "")
    #expect(m.state == .offerDownload && !m.recorder.isRecording)
    m.cancel()
    #expect(m.state == .idle)
}
