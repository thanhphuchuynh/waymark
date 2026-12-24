import SwiftUI
import WaymarkKit

/// Screen 2: the notes of one list, searchable, with a "N notes" bottom bar.
struct NoteListView: View {
    let browser: Browser
    let item: SidebarItem
    @Binding var path: [Route]
    @State private var search = ""

    var body: some View {
        let name = item.title(in: browser.library)
        let count = browser.visibleNotes.count
        List { NotesSection(browser: browser) }
            .overlay { NoteListState(browser: browser, name: name, newNote: newNote) }
            .navigationTitle(name)
            .searchable(text: $search, prompt: "Search \(name)")
            .onChange(of: search) { _, q in Task { await browser.setQuery(q) } }
            // Also on the way back from a note or the Library, which share this browser.
            .onAppear {
                // Coming back from this list's own note keeps a "Search all notebooks" widening.
                if browser.selection != item { browser.searchAll = false }
                Task { await browser.select(item); await browser.setQuery(search) }
            }
            .toolbar {
                ToolbarItemGroup(placement: .bottomBar) {
                    Spacer()
                    Text(count == 1 ? "1 note" : "\(count) notes").font(.caption)
                    Spacer()
                    if item != .trash {
                        NewNoteButton(action: newNote)
                    }
                }
            }
    }

    private func newNote() async {
        await browser.createNote()
        if let id = browser.selectedNoteId { path.append(.note(id)) }
    }
}

/// The rows of the browser's visible notes, opening the note on tap.
struct NotesSection: View {
    let browser: Browser

    var body: some View {
        ForEach(browser.visibleNotes, id: \.meta.id) { n in
            NavigationLink(value: Route.note(n.meta.id)) { NoteRow(note: n) }
                .swipeActions(edge: .trailing) {
                    if n.meta.trashed {
                        Button("Restore", systemImage: "arrow.uturn.backward") { act(n.meta) { await browser.restore() } }
                            .tint(.blue)
                    } else {
                        Button("Trash", systemImage: "trash", role: .destructive) { act(n.meta) { await browser.trash() } }
                    }
                }
                .swipeActions(edge: .leading) {
                    if !n.meta.trashed {
                        Button(n.meta.pinned ? "Unpin" : "Pin", systemImage: n.meta.pinned ? "pin.slash" : "pin") {
                            act(n.meta) { await browser.setPinned(!n.meta.pinned) }
                        }
                        .tint(.orange)
                    }
                }
        }
    }

    /// Browser actions work on the open note: open this one first.
    private func act(_ m: NoteMeta, _ op: @escaping @MainActor () async -> Void) {
        Task { await browser.selectNote(m.id); await op() }
    }
}
