import AVFoundation
import SwiftUI

/// Plays vault recordings, one at a time. One per library.
@MainActor
public final class AudioPlayer: ObservableObject {
    /// The hash of the recording that is sounding now.
    @Published public private(set) var playing: String?
    /// How far `current` has got, 0…1.
    @Published public private(set) var progress = 0.0
    /// Seconds into `current`, for highlighting the word being spoken.
    @Published public private(set) var currentTime: TimeInterval = 0
    /// The recording playing, paused or loading.
    @Published public private(set) var current: String?
    /// `current`'s length in seconds, once loaded.
    @Published public private(set) var duration: TimeInterval = 0
    /// Playback speed.
    @Published public var rate: Float = 1 {
        didSet { player?.rate = rate }
    }

    private var player: AVAudioPlayer?
    private var ticker: Task<Void, Never>?
    private let load: (String) async -> Data?

    /// Whether playing may start now (not while recording).
    public var allowed: @MainActor () -> Bool = { true }
    /// Whether a recording is a locked note's.
    var locked: @MainActor (String) -> Bool = { _ in false }
    /// Called as a locked note's recording starts and every `useInterval` while it plays, so
    /// the idle lock waits for it.
    var stillUsed: @MainActor () async -> Void = {}
    var useInterval: Duration = .seconds(60)
    private var currentLocked = false

    public init(load: @escaping (String) async -> Data?) { self.load = load }

    /// Seconds; nil for bytes that don't play.
    public nonisolated static func length(of data: Data) -> TimeInterval? { try? AVAudioPlayer(data: data).duration }

    public func toggle(hash: String) async {
        if current == hash {
            guard let player else { return }   // still loading
            if player.isPlaying { pause() } else { play() }
        } else if await open(hash) {
            play()
        }
    }

    /// Moves to `time` in `hash`, loading it (paused) if it isn't the current one.
    public func seek(hash: String, to time: TimeInterval) async {
        if current != hash, !(await open(hash)) { return }
        move(to: time)
    }

    /// Back or forward in the current recording.
    public func skip(_ seconds: TimeInterval) {
        guard let player else { return }
        move(to: player.currentTime + seconds)
    }

    private func move(to time: TimeInterval) {
        guard let player else { return }
        // Just short of the end: at the end itself a player starts over.
        player.currentTime = min(max(0, time), max(0, player.duration - 0.05))
        currentTime = player.currentTime
        progress = player.duration > 0 ? currentTime / player.duration : 0
    }

    private func open(_ hash: String) async -> Bool {
        stop()
        current = hash
        currentLocked = locked(hash)
        let data = await load(hash)
        guard current == hash, player == nil else { return false }   // another one was tapped meanwhile
        guard let data, let p = try? AVAudioPlayer(data: data) else { current = nil; return false }
        p.enableRate = true
        p.rate = rate
        player = p
        duration = p.duration
        return true
    }

    public func stop() {
        pause()
        player = nil
        current = nil
        progress = 0
        currentTime = 0
        duration = 0
    }

    /// Stops the current recording if `gone` says so (its note can't be opened any more).
    func stop(if gone: (String) -> Bool) {
        if let current, gone(current) { stop() }
    }

    /// The notes locked: a locked note's recording stops and leaves memory.
    func stopIfLocked() {
        if currentLocked { stop() }
    }

    private func pause() {
        ticker?.cancel()
        player?.pause()
        playing = nil
    }

    private func play() {
        guard allowed() else { return }
        #if os(iOS)
        try? AVAudioSession.sharedInstance().setCategory(.playback)   // heard with the silent switch on
        try? AVAudioSession.sharedInstance().setActive(true)
        #endif
        guard let player, player.play() else { return }
        playing = current
        ticker = Task { [weak self] in
            var nextUse = ContinuousClock.now
            while !Task.isCancelled {
                if let self, self.currentLocked, .now >= nextUse {
                    nextUse = .now + self.useInterval
                    await self.stillUsed()
                }
                try? await Task.sleep(for: .milliseconds(100))
                guard !Task.isCancelled, let self, let p = self.player else { return }
                // A finished player is back at 0: the bar empties by itself.
                self.progress = p.duration > 0 ? p.currentTime / p.duration : 0
                self.currentTime = p.currentTime
                if !p.isPlaying { self.playing = nil; return }
            }
        }
    }
}

/// `m:ss`.
public func recordingTime(_ seconds: TimeInterval) -> String {
    let s = Int(seconds.rounded())
    return "\(s / 60):" + String(format: "%02d", s % 60)
}

/// A recording reference in the editor, once its length is known.
public struct AudioCard: Hashable, Sendable {
    public let hash: String, name: String
    public let length: TimeInterval
    public static let height: CGFloat = 56

    public init(hash: String, name: String, length: TimeInterval) {
        self.hash = hash
        self.name = name.isEmpty ? "Recording" : name
        self.length = length
    }
}

/// The card under a recording reference. With `open` (the Mac) the round button plays and the
/// rest opens the playback panel; without it the whole card is the Play/Pause button.
public struct AudioCardView: View {
    let card: AudioCard
    @ObservedObject var player: AudioPlayer
    var line: String?
    var transcribe: (() -> Void)?
    var playable: Bool
    var open: (() -> Void)?

    public init(card: AudioCard, player: AudioPlayer, line: String? = nil,
                transcribe: (() -> Void)? = nil, playable: Bool = true, open: (() -> Void)? = nil) {
        self.playable = playable
        self.card = card
        self.player = player
        self.line = line
        self.transcribe = transcribe
        self.open = open
    }

    public var body: some View {
        let playing = player.playing == card.hash
        let toggle = { _ = Task { await player.toggle(hash: card.hash) } }
        let icon = Image(systemName: playing ? "pause.circle.fill" : "play.circle.fill").font(.system(size: 30))
        Group {
            if let open {
                HStack(spacing: 12) {
                    Button(action: toggle) { icon.frame(minWidth: 44, minHeight: 44).contentShape(Rectangle()) }
                        .accessibilityLabel(playing ? "Pause" : "Play")
                        .accessibilityValue("\(card.name), \(recordingTime(card.length))")
                        .disabled(!playable)
                    details
                        .contentShape(Rectangle())
                        .onTapGesture(perform: open)
                        .accessibilityAddTraits(.isButton)
                        .accessibilityAction(.default, open)
                    if let transcribe { Button("Transcribe", action: transcribe).buttonStyle(.borderless).font(.callout) }
                }
                .modifier(CardBackground())
            } else {
                Button(action: toggle) {
                    HStack(spacing: 12) {
                        icon
                        details
                    }
                    .modifier(CardBackground())
                }
                .accessibilityLabel(playing ? "Pause" : "Play")
                .accessibilityValue("\(card.name), \(recordingTime(card.length))")
            }
        }
        .buttonStyle(.plain)
    }

    private var details: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack {
                Text(card.name).lineLimit(1)
                Spacer(minLength: 8)
                Text(recordingTime(card.length)).monospacedDigit().foregroundStyle(.secondary)
            }
            .font(.callout)
            if let line { Text(line).font(.caption).foregroundStyle(.secondary).lineLimit(1) }
            ProgressView(value: player.current == card.hash ? min(1, player.progress) : 0).controlSize(.small)
        }
    }
}

private struct CardBackground: ViewModifier {
    func body(content: Content) -> some View {
        content
            .padding(.horizontal, 12)
            .frame(maxWidth: .infinity, minHeight: AudioCard.height, maxHeight: AudioCard.height)
            .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 10))
            .contentShape(Rectangle())
    }
}

/// The card with its transcript's first line, or a Transcribe button.
public struct RecordingCard: View {
    public let card: AudioCard
    public let noteId: String
    public weak var browser: Browser?
    let player: AudioPlayer
    /// Before playback opens (the iPhone leaves the text, so no key reaches a caret out of sight).
    var opening: () -> Void
    @State private var line: String?
    @State private var loaded = false
    @State private var busy = false
    @State private var problem: String?

    public init(card: AudioCard, noteId: String, browser: Browser?, player: AudioPlayer, opening: @escaping () -> Void = {}) {
        self.opening = opening
        self.card = card
        self.noteId = noteId
        self.browser = browser
        self.player = player
    }

    public var body: some View {
        AudioCardView(card: card, player: player,
                      line: busy ? "Transcribing…" : problem ?? line,
                      transcribe: loaded && line == nil && !busy ? { transcribe() } : nil,
                      playable: browser?.library.recorder.state == .idle,
                      open: {
                          // Playback can't show over the recording sheet (and couldn't play).
                          guard browser?.library.recorder.state == .idle else { return }
                          opening()
                          browser?.panel = .recording(card.hash)
                      })
            .task(id: browser?.library.mediaTextRevision) { await load() }
    }

    private func load() async {
        if let t = await browser?.library.transcript(noteId: noteId, hash: card.hash) {
            let first = transcriptLines(t.text, t.words).first.map { lineText($0, t.text, t.words) }
            line = first ?? (t.text.isEmpty ? "No speech found" : t.text)
        }
        loaded = true
    }

    private func transcribe() {
        guard let library = browser?.library else { return }
        busy = true
        problem = nil
        Task {
            problem = await library.recorder.transcribe(noteId: noteId, hash: card.hash)
            busy = false
        }
    }
}

/// The text of the words in `range`.
public func lineText(_ range: Range<Int>, _ text: String, _ words: [Word]) -> String {
    let s = text as NSString
    let from = range.lowerBound == 0 ? 0 : Int(words[range.lowerBound].from)
    let to = range.upperBound < words.count ? Int(words[range.upperBound].from) : s.length
    return s.substring(with: NSRange(location: from, length: max(0, to - from))).trimmingCharacters(in: .whitespacesAndNewlines)
}

/// A transcript in lines, each line's text built once. Only the line holding the word being
/// spoken is rebuilt, with its highlight, so a long transcript redraws one line a tick.
public struct TranscriptLayout {
    public let lines: [Range<Int>]
    /// Each line without a highlight.
    public let texts: [AttributedString]
    private let text: String, words: [Word]

    public init(_ text: String = "", _ words: [Word] = []) {
        (self.text, self.words) = (text, words)
        lines = transcriptLines(text, words)
        texts = lines.map { transcriptLine($0, text, words, current: nil) }
    }

    /// The line holding `word`.
    public func line(of word: Int?) -> Int? { word.flatMap { w in lines.firstIndex { $0.contains(w) } } }

    /// Line `i`, with `word` highlighted if it's on it.
    public func text(_ i: Int, current word: Int?) -> AttributedString {
        guard let word, lines[i].contains(word) else { return texts[i] }
        return transcriptLine(lines[i], text, words, current: word)
    }
}

/// The words in `line` of a transcript, each a `wm-word:/<index>` link, `current` highlighted.
public func transcriptLine(_ line: Range<Int>, _ text: String, _ words: [Word], current: Int?) -> AttributedString {
    let s = text as NSString
    var out = AttributedString(), at = line.lowerBound == 0 ? 0 : Int(words[line.lowerBound].from)
    for i in line {
        let w = words[i]
        let from = max(at, min(Int(w.from), s.length)), to = max(from, min(Int(w.to), s.length))
        out += AttributedString(s.substring(with: NSRange(location: at, length: from - at)))
        var piece = AttributedString(s.substring(with: NSRange(location: from, length: to - from)))
        piece.link = URL(string: "wm-word:/\(i)")
        if i == current { piece.backgroundColor = Color.accentColor.opacity(0.35) }
        out += piece
        at = to
    }
    let end = line.upperBound < words.count ? Int(words[line.upperBound].from) : s.length
    out += AttributedString(s.substring(with: NSRange(location: at, length: max(0, end - at))).trimmingCharacters(in: .whitespacesAndNewlines))
    return out
}
