import SwiftUI
import WaymarkKit

/// One note: its title and a plain body editor, saved through the browser as the Mac does.
struct NoteView: View {
    let browser: Browser
    let id: String

    var body: some View {
        Group {
            if let note = browser.openNote, note.meta.id == id {
                NoteEditor(note: note, browser: browser)
            } else {
                ProgressView()
            }
        }
        .navigationBarTitleDisplayMode(.inline)
        .task(id: id) { if browser.selectedNoteId != id { await browser.selectNote(id) } }
    }
}

private struct NoteEditor: View {
    let note: NoteWithVersion
    let browser: Browser
    @State private var title = ""
    @State private var text = ""
    @State private var seeded = false
    @FocusState private var titleFocused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            TextField("Untitled", text: $title)
                .font(.title.bold())
                .focused($titleFocused)
                .accessibilityIdentifier("title")
                .padding(.horizontal)
                .onChange(of: title) { _, t in
                    if titleFocused, t != note.meta.title { browser.queueTitle(t, for: note.meta.id) }
                }
            TextEditor(text: $text)
                .accessibilityIdentifier("body")
                .padding(.horizontal, 12)
                // The first change is loading the note's own text: no edit to send.
                .onChange(of: text) { _, t in browser.type(text: t, in: note.meta.id) }
        }
        .onAppear {
            // Only once: a second appear (a cancelled swipe back) mustn't put older text over typing.
            guard !seeded else { return }
            seeded = true
            title = note.meta.title
            text = note.body
            if note.meta.title.isEmpty && note.body.isEmpty { titleFocused = true }
        }
    }
}
