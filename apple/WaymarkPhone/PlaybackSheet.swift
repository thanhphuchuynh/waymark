import SwiftUI
import UIKit
import WaymarkKit

/// A recording of the open note: the transcript following the sound, and the Mac panel's controls.
struct PlaybackSheet: View {
    let browser: Browser
    let editor: EditorHandle
    let noteId: String
    let hash: String
    @ObservedObject var player: AudioPlayer
    @State private var transcript: (text: String, words: [Word])?
    @State private var lines: [Range<Int>] = []
    @State private var loaded = false
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let mine = player.current == hash
        let time = mine ? player.currentTime : 0
        let word = mine ? wordIndex(at: time, in: transcript?.words ?? []) : nil
        NavigationStack {
            VStack(alignment: .leading, spacing: 12) {
                transcriptView(word: word)
                Divider()
                controls(time)
                HStack {
                    Button { UIPasteboard.general.string = transcript?.text ?? "" } label: {
                        Text("Copy Transcript").frame(minHeight: 44).contentShape(.rect)
                    }
                    Spacer()
                    Button {
                        if editor.insertText(transcript?.text ?? "", hash) { dismiss() }
                        else { UINotificationFeedbackGenerator().notificationOccurred(.error) }
                    } label: {
                        Text("Insert into Note").frame(minHeight: 44).contentShape(.rect)
                    }
                }
                .disabled(transcript?.text.isEmpty != false)
            }
            .padding(.horizontal, 20)
            .navigationTitle(name)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button { dismiss() } label: {
                        Image(systemName: "xmark").frame(minWidth: 44, minHeight: 44).contentShape(.rect)
                    }
                    .accessibilityLabel("Close")
                }
            }
        }
        .presentationDetents([.medium, .large])
        .task(id: browser.library.mediaTextRevision) {
            transcript = await browser.library.transcript(noteId: noteId, hash: hash)
            lines = transcript.map { transcriptLines($0.text, $0.words) } ?? []
            loaded = true
        }
    }

    private func controls(_ time: TimeInterval) -> some View {
        HStack(spacing: 8) {
            Text(recordingTime(time.rounded(.down))).monospacedDigit().foregroundStyle(.secondary)
            Spacer()
            iconButton("Back 15 seconds", "gobackward.15") { player.skip(-15) }
            iconButton(player.playing == hash ? "Pause" : "Play", player.playing == hash ? "pause.fill" : "play.fill") {
                Task { await player.toggle(hash: hash) }
            }
            .font(.title)
            .accessibilityIdentifier("playbackToggle")
            .disabled(browser.library.recorder.state != .idle)   // playing would take the microphone's session
            iconButton("Forward 15 seconds", "goforward.15") { player.skip(15) }
            Spacer()
            Menu {
                Picker("Speed", selection: $player.rate) {
                    ForEach([0.75, 1, 1.25, 1.5, 2] as [Float], id: \.self) { Text("\($0.formatted())×").tag($0) }
                }
            } label: {
                Text("\(player.rate.formatted())×").monospacedDigit().frame(minWidth: 44, minHeight: 44)
            }
            .accessibilityLabel("Speed")
        }
        .font(.title3)
    }

    private func iconButton(_ label: String, _ symbol: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol).frame(minWidth: 44, minHeight: 44).contentShape(.rect)
        }
        .accessibilityLabel(label)
    }

    /// The word alone, without the punctuation after it.
    private func spokenWord(_ i: Int, _ t: (text: String, words: [Word])) -> String {
        let s = t.text as NSString, w = t.words[i]
        let from = min(Int(w.from), s.length)
        return s.substring(with: NSRange(location: from, length: max(0, min(Int(w.to), s.length) - from)))
    }

    private var name: String {
        let body = browser.openNote?.body ?? ""
        let names = markdownRuns(body).lazy.compactMap { if case .audio(hash, let n) = $0.style { n } else { nil } }
        return names.first.flatMap { $0.isEmpty ? nil : $0 } ?? "Recording"
    }

    /// Past lines grey, the word being spoken highlighted; a tap on a word moves there.
    private func transcriptView(word: Int?) -> some View {
        let current = word.flatMap { w in lines.firstIndex { $0.contains(w) } }
        return ScrollViewReader { scroll in
            ScrollView {
                VStack(alignment: .leading, spacing: 8) {
                    if let transcript {
                        if lines.isEmpty { Text(transcript.text.isEmpty ? "No speech found" : transcript.text).textSelection(.enabled) }
                        ForEach(Array(lines.enumerated()), id: \.offset) { i, line in
                            Text(transcriptLine(line, transcript.text, transcript.words, current: word))
                                .tint(i < (current ?? 0) ? Color.secondary : Color.primary)
                                .accessibilityValue(i == current ? word.map { "Speaking: \(spokenWord($0, transcript))" } ?? "" : "")
                                .id(i)
                        }
                    } else if loaded {
                        Text("No transcript. Use Transcribe on the card.").foregroundStyle(.secondary)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.top, 8)
            }
            .onChange(of: current) { _, i in if let i { withAnimation { scroll.scrollTo(i, anchor: .center) } } }
        }
        .environment(\.openURL, OpenURLAction { url in
            if let i = Int(url.lastPathComponent), let words = transcript?.words, words.indices.contains(i) {
                Task { await player.seek(hash: hash, to: Double(words[i].startMs) / 1000) }
            }
            return .handled
        })
    }

}
