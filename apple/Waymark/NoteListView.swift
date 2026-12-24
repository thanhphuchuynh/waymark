import SwiftUI
import WaymarkKit

struct NoteListView: View {
    @Bindable var browser: Browser

    var body: some View {
        let notes = browser.visibleNotes
        let name = browser.selection.title(in: library)
        List(selection: Binding(get: { browser.selectedNoteId }, set: { id in Task { await browser.selectNote(id) } })) {
            if !library.unreadable.isEmpty {
                let n = library.unreadable.count
                Label(n == 1 ? "1 note couldn’t be read. It’s left untouched on disk."
                             : "\(n) notes couldn’t be read. They’re left untouched on disk.",
                      systemImage: "exclamationmark.triangle")
                    .font(.caption).foregroundStyle(.orange).selectionDisabled()
            }
            ForEach(notes, id: \.meta.id) { n in
                NoteRow(note: n).tag(n.meta.id).contextMenu { menu(n.meta) }
                    .draggable(n.meta.id)
            }
        }
        .overlay {
            if notes.isEmpty {
                if browser.query.isEmpty { EmptyNotebookView(name: name, browser: browser) }
                else { NoResultsView(name: name, browser: browser) }
            }
        }
        // Markdown or text files dropped on the list become notes here.
        .dropDestination(for: URL.self) { urls, _ in
            let files = urls.filter { $0.isFileURL && importExtensions.contains($0.pathExtension.lowercased()) }
            guard !files.isEmpty else { return false }
            Task { await runImport(files, into: browser) }
            return true
        }
        .onDeleteCommand {
            if browser.openNote?.meta.trashed == false { Task { await browser.trash() } }
        }
        .navigationTitle(name)
        .navigationSubtitle(notes.count == 1 ? "1 note" : "\(notes.count) notes")
        .searchable(text: $browser.searchText, placement: .toolbar, prompt: "Search \(name)")
        .onChange(of: browser.searchText) { _, q in Task { await browser.setQuery(q) } }
        .onChange(of: browser.selection) { _, _ in browser.searchAll = false }
        .toolbar {
            ToolbarItemGroup {
                Menu {
                    Picker("Sort By", selection: $browser.sort) {
                        Text("Date Edited").tag(NoteSort.edited)
                        Text("Date Created").tag(NoteSort.created)
                        Text("Title").tag(NoteSort.title)
                    }
                    .pickerStyle(.inline)
                } label: { Label("Sort", systemImage: "arrow.up.arrow.down") }
                .help("Sort notes")
                if browser.selection == .trash {
                    Button { Task { await library.emptyTrash() } } label: { Label("Empty Trash", systemImage: "trash.slash") }
                        .disabled(notes.isEmpty).help("Empty Trash")
                } else {
                    Button { Task { await browser.createNote() } } label: { Label("New Note", systemImage: "square.and.pencil") }
                        .help("New note (⌘N)")
                }
            }
        }
    }

    @ViewBuilder private func menu(_ m: NoteMeta) -> some View {
        if m.trashed {
            Button("Restore") { Task { await browser.selectNote(m.id); await browser.restore() } }
        } else {
            Button(m.pinned ? "Unpin" : "Pin") { Task { await browser.selectNote(m.id); await browser.setPinned(!m.pinned) } }
            Button("Move to Trash") { Task { await browser.selectNote(m.id); await browser.trash() } }
        }
    }
}

struct NoteRow: View {
    let note: NoteSummary

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 4) {
                if note.meta.pinned { Image(systemName: "pin.fill").font(.caption2).foregroundStyle(.secondary) }
                Text(note.meta.title.isEmpty ? "Untitled" : note.meta.title).font(.headline).lineLimit(1)
            }
            if let found = note.foundIn {
                Text(found.label).font(.caption2.weight(.semibold))
                    .padding(.horizontal, 6).padding(.vertical, 1)
                    .foregroundStyle(.blue)
                    .background(.blue.opacity(0.15), in: .rect(cornerRadius: 4))
            }
            if !note.snippet.isEmpty {
                Text(note.snippet).font(.callout).foregroundStyle(.secondary).lineLimit(2)
            }
            HStack(spacing: 6) {
                TimelineView(.periodic(from: .now, by: 60)) { c in
                    Text(noteDate(note.meta.updatedAt, now: c.date))
                }
                if let s = note.meta.status { Circle().fill(s.color).frame(width: 6, height: 6).accessibilityLabel(s.label) }
                ForEach(note.meta.tags.prefix(3), id: \.self) { Text("#\($0)") }
                if note.meta.agent { AgentMark(label: true) }
            }
            .font(.caption).foregroundStyle(.secondary).lineLimit(1)
        }
        .padding(.vertical, 3)
    }
}
