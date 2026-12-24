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
                if item != .reminders {
                    ToolbarItem(placement: .primaryAction) { SortMenu(browser: browser, item: item) }
                }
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

/// Date Edited, Date Created, Title or Due Date; a status list can group by due date.
private struct SortMenu: View {
    @Bindable var browser: Browser
    let item: SidebarItem

    var body: some View {
        Menu {
            Picker("Sort By", selection: $browser.sort) {
                Text("Date Edited").tag(NoteSort.edited)
                Text("Date Created").tag(NoteSort.created)
                Text("Title").tag(NoteSort.title)
                Text("Due Date").tag(NoteSort.due)
            }
            if case .status = item { Toggle("Group by Due Date", isOn: $browser.groupByDue) }
        } label: { Label("Sort", systemImage: "arrow.up.arrow.down") }
    }
}

/// The rows of the browser's visible notes, opening the note on tap: the Reminders list in its
/// groups, a status list by due date when asked, search results as ranked.
struct NotesSection: View {
    let browser: Browser
    @State private var snoozing: NoteSummary?

    var body: some View {
        let notes = browser.visibleNotes
        ForEach(groups(notes), id: \.title) { group in
            if let title = group.title {
                Section(title) { rows(group.notes) }
            } else {
                rows(group.notes)
            }
        }
    }

    private func groups(_ notes: [NoteSummary]) -> [(title: String?, notes: [NoteSummary])] {
        guard browser.query.trimmingCharacters(in: .whitespaces).isEmpty else { return [(nil, notes)] }
        if browser.selection == .reminders { return browser.library.reminderGroups().map { (reminderGroupTitle($0.0), $0.1) } }
        if case .status = browser.selection, browser.groupByDue { return dueSections(notes).map { (dueGroupTitle($0.0), $0.1) } }
        return [(nil, notes)]
    }

    private func rows(_ notes: [NoteSummary]) -> some View {
        ForEach(notes, id: \.meta.id) { n in
            let reminderRow = browser.selection == .reminders && n.reminder != nil && !n.meta.trashed
            NavigationLink(value: Route.note(n.meta.id)) {
                NoteRow(note: n, notebook: browser.selection == .reminders
                        ? n.meta.notebookId.flatMap { id in flatNotebooks(browser.library.notebooks).first { $0.0.id == id }?.0.name } ?? "Inbox"
                        : nil)
            }
                .swipeActions(edge: .trailing) {
                    if n.meta.trashed {
                        Button("Restore", systemImage: "arrow.uturn.backward") { act(n.meta) { await browser.restore() } }
                            .tint(.blue)
                    } else {
                        Button("Trash", systemImage: "trash", role: .destructive) { act(n.meta) { await browser.trash() } }
                        if reminderRow {
                            Button("Snooze", systemImage: "zzz") { snoozing = n }.tint(.indigo)
                        }
                    }
                }
                .swipeActions(edge: .leading) {
                    if reminderRow {
                        Button("Done", systemImage: "checkmark") { remind(n, .done) }.tint(.green)
                    }
                    if !n.meta.trashed {
                        Button(n.meta.pinned ? "Unpin" : "Pin", systemImage: n.meta.pinned ? "pin.slash" : "pin") {
                            act(n.meta) { await browser.setPinned(!n.meta.pinned) }
                        }
                        .tint(.orange)
                    }
                }
                // On the row: a modifier on the ForEach would be copied onto every row anyway.
                .confirmationDialog("Snooze", isPresented: Binding(get: { snoozing?.meta.id == n.meta.id },
                                                                   set: { if !$0 { snoozing = nil } })) {
                    Button("10 Minutes") { remind(n, .snooze10) }
                    Button("1 Hour") { remind(n, .snooze60) }
                    Button("Tomorrow 09:00") { remind(n, .tomorrow9) }
                }
                .contextMenu {
                    if !n.meta.trashed {
                        if n.reminder != nil {
                            Button("Edit Reminder…", systemImage: "alarm") { browser.metaSheet = .reminder(n.meta.id) }
                            Button("Remove Reminder", systemImage: "bell.slash", role: .destructive) {
                                Task { await browser.library.clearReminder(id: n.meta.id) }
                            }
                        } else {
                            Button("Remind Me…", systemImage: "alarm") { browser.metaSheet = .reminder(n.meta.id) }
                        }
                        Button("Due Date…", systemImage: "calendar") { browser.metaSheet = .due(n.meta.id) }
                    }
                }
        }
    }

    /// Done and Snooze: the due occurrence, or the next one on an Upcoming row.
    private func remind(_ n: NoteSummary, _ a: ReminderAction) {
        let v = n.reminder
        Task { await browser.library.reminders.handle(a, noteId: n.meta.id, key: v?.dueKey ?? v?.nextKey ?? "") }
    }

    /// Browser actions work on the open note: open this one first.
    private func act(_ m: NoteMeta, _ op: @escaping @MainActor () async -> Void) {
        Task { await browser.selectNote(m.id); await op() }
    }
}
