import AppKit
import SwiftUI
import WaymarkKit

/// The right panel in recording mode: the transcript following the sound, and the controls.
struct PlaybackPanel: View {
    let browser: Browser
    let editor: EditorController
    let noteId: String
    let hash: String
    @ObservedObject var player: AudioPlayer
    @State private var transcript: (text: String, words: [Word])?
    @State private var lines: [Range<Int>] = []
    @State private var loaded = false
    @FocusState private var focused: Bool

    var body: some View {
        let mine = player.current == hash
        let time = mine ? player.currentTime : 0
        let word = mine ? wordIndex(at: time, in: transcript?.words ?? []) : nil
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .top) {
                Text(name).font(.headline).lineLimit(2)
                Spacer()
                Button("Close", systemImage: "xmark") { browser.panel = nil }
                    .labelStyle(.iconOnly).buttonStyle(.borderless)
            }
            transcriptView(word: word)
            Divider()
            HStack(spacing: 18) {
                Text(recordingTime(time.rounded(.down))).monospacedDigit().foregroundStyle(.secondary)
                Spacer()
                Button("Back 15 seconds", systemImage: "gobackward.15") { player.skip(-15) }
                Button(player.playing == hash ? "Pause" : "Play", systemImage: player.playing == hash ? "pause.fill" : "play.fill") { toggle() }
                    .font(.title2)
                Button("Forward 15 seconds", systemImage: "goforward.15") { player.skip(15) }
                Spacer()
                Picker("Speed", selection: $player.rate) {
                    ForEach([0.75, 1, 1.25, 1.5, 2] as [Float], id: \.self) { Text("\($0.formatted())×").tag($0) }
                }
                .labelsHidden().fixedSize()
            }
            .labelStyle(.iconOnly).buttonStyle(.borderless)
            HStack(spacing: 14) {
                Button("Copy Transcript") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(transcript?.text ?? "", forType: .string)
                }
                Button("Insert into Note", action: insert)
            }
            .buttonStyle(.link).font(.callout)
            .disabled(transcript?.text.isEmpty != false)
        }
        .padding(14)
        .contentShape(Rectangle())
        .focusable()
        .focusEffectDisabled()
        .focused($focused)
        .onTapGesture { focused = true }
        .onKeyPress(.space) { toggle(); return .handled }
        .onAppear { focused = true }
        .task(id: browser.library.mediaTextRevision) {
            transcript = await browser.library.transcript(noteId: noteId, hash: hash)
            lines = transcript.map { transcriptLines($0.text, $0.words) } ?? []
            loaded = true
        }
    }

    private var name: String {
        let body = browser.openNote?.body ?? ""
        let names = markdownRuns(body).lazy.compactMap { if case .audio(hash, let n) = $0.style { n } else { nil } }
        return names.first.flatMap { $0.isEmpty ? nil : $0 } ?? "Recording"
    }

    /// Past lines grey, the word being spoken highlighted; a click on a word moves there.
    private func transcriptView(word: Int?) -> some View {
        let current = word.flatMap { w in lines.firstIndex { $0.contains(w) } }
        return ScrollViewReader { scroll in
            ScrollView {
                VStack(alignment: .leading, spacing: 8) {
                    if let transcript {
                        if lines.isEmpty { Text(transcript.text.isEmpty ? "No speech found" : transcript.text).textSelection(.enabled) }
                        ForEach(Array(lines.enumerated()), id: \.offset) { i, line in
                            Text(attributed(line, transcript, word: word))
                                .tint(i < (current ?? 0) ? Color.secondary : Color.primary)
                                .id(i)
                        }
                    } else if loaded {
                        Text("No transcript. Use Transcribe on the card.").foregroundStyle(.secondary)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .onChange(of: current) { _, i in if let i { scroll.scrollTo(i, anchor: .center) } }
        }
        .environment(\.openURL, OpenURLAction { url in
            if let i = Int(url.lastPathComponent), let words = transcript?.words, words.indices.contains(i) {
                Task { await player.seek(hash: hash, to: Double(words[i].startMs) / 1000) }
                focused = true
            }
            return .handled
        })
    }

    /// Each word a link.
    private func attributed(_ line: Range<Int>, _ t: (text: String, words: [Word]), word: Int?) -> AttributedString {
        let s = t.text as NSString
        var out = AttributedString(), at = line.lowerBound == 0 ? 0 : Int(t.words[line.lowerBound].from)
        for i in line {
            let w = t.words[i]
            let from = max(at, min(Int(w.from), s.length)), to = max(from, min(Int(w.to), s.length))
            out += AttributedString(s.substring(with: NSRange(location: at, length: from - at)))
            var piece = AttributedString(s.substring(with: NSRange(location: from, length: to - from)))
            piece.link = URL(string: "wm-word:/\(i)")
            if i == word { piece.backgroundColor = Color.accentColor.opacity(0.35) }
            out += piece
            at = to
        }
        let end = line.upperBound < t.words.count ? Int(t.words[line.upperBound].from) : s.length
        out += AttributedString(s.substring(with: NSRange(location: at, length: max(0, end - at))).trimmingCharacters(in: .whitespacesAndNewlines))
        return out
    }

    private func toggle() { Task { await player.toggle(hash: hash) } }

    private func insert() {
        guard let tv = editor.textView, tv.isEditable, !tv.hasMarkedText(), let at = audioRange(hash, in: tv.string),
              let c = textInsertion(transcript?.text ?? "", after: at, in: tv.string) else { NSSound.beep(); return }
        applyCommand(c, in: tv)
    }
}
