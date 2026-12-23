import AppKit
import SwiftUI
import WaymarkKit

/// One recording card in the editor. It can take focus, and like an image it then keeps every
/// key and edit command off the text.
final class RecordingCardView: ImageFocusView {
    private var host: NSHostingView<RecordingCard>?
    private var content: RecordingCard?

    func show(_ new: RecordingCard) {
        guard new.card != content?.card || new.noteId != content?.noteId else { return }
        content = new
        if let host { host.rootView = new; return }
        let host = NSHostingView(rootView: new)
        host.sizingOptions = []   // the editor sets the frame
        host.frame = bounds
        host.autoresizingMask = [.width, .height]
        addSubview(host)
        self.host = host
    }

    /// Space.
    override func previewImage() {
        guard let content, let player = content.browser?.library.audio else { return }
        Task { await player.toggle(hash: content.card.hash) }
    }
}

/// The card with its transcript's first line, or a Transcribe button.
struct RecordingCard: View {
    let card: AudioCard
    let noteId: String
    weak var browser: Browser?
    let player: AudioPlayer
    @State private var line: String?
    @State private var loaded = false
    @State private var busy = false
    @State private var problem: String?

    var body: some View {
        AudioCardView(card: card, player: player,
                      line: busy ? "Transcribing…" : problem ?? line,
                      transcribe: loaded && line == nil && !busy ? { transcribe() } : nil,
                      open: { browser?.panel = .recording(card.hash) })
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
func lineText(_ range: Range<Int>, _ text: String, _ words: [Word]) -> String {
    let s = text as NSString
    let from = range.lowerBound == 0 ? 0 : Int(words[range.lowerBound].from)
    let to = range.upperBound < words.count ? Int(words[range.upperBound].from) : s.length
    return s.substring(with: NSRange(location: from, length: max(0, to - from))).trimmingCharacters(in: .whitespacesAndNewlines)
}
