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
            ForEach(Array(groups(notes).enumerated()), id: \.offset) { _, group in
                if let title = group.title {
                    Section(title) { rows(group.notes) }
                } else {
                    rows(group.notes)
                }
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
        .navigationSubtitle(listSubtitle(notes.count, in: browser.selection))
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
                        Text("Due Date").tag(NoteSort.due)
                    }
                    .pickerStyle(.inline)
                    if case .status = browser.selection { Toggle("Group by Due Date", isOn: $browser.groupByDue) }
                } label: { Label("Sort", systemImage: "arrow.up.arrow.down") }
                .help("Sort notes")
                if browser.selection == .trash {
                    Button { Task { await library.emptyTrash() } } label: { Label("Empty Trash", systemImage: "trash.slash") }
                        .disabled(notes.isEmpty).help("Empty Trash")
                } else {
                    newNoteButton
                }
            }
        }
    }

    /// A click makes a note; the arrow has the templates.
    private var newNoteButton: some View {
        let templates = browser.selection == .templates
        return Menu {
            Button(templates ? "Blank Template" : "Blank Note") { Task { await browser.createNote() } }
                .keyboardShortcut("n")
            // A section has its own separators.
            if library.templateEntries.isEmpty { Divider() }
            TemplateMenu(browser: browser, heading: "From template") {
                TodaysNoteButton(browser: browser)
            }
        } label: {
            Label(templates ? "New Template" : "New Note", systemImage: "square.and.pencil")
        } primaryAction: {
            Task { await browser.createNote() }
        }
        .help(templates ? "New template (⌘N)" : "New note (⌘N)")
        // AppKit keeps a toolbar menu's items as first built: a new menu when they change.
        .id([String(templates)] + library.templateEntries.map { "\($0.id) \($0.title)" })
    }

    /// The Reminders list in its groups; a status list by due date when asked; search results as ranked.
    private func groups(_ notes: [NoteSummary]) -> [(title: String?, notes: [NoteSummary])] {
        guard browser.query.trimmingCharacters(in: .whitespaces).isEmpty else { return [(nil, notes)] }
        if browser.selection == .reminders { return library.reminderGroups().map { (reminderGroupTitle($0.0), $0.1) } }
        if case .status = browser.selection, browser.groupByDue { return dueSections(notes).map { (dueGroupTitle($0.0), $0.1) } }
        return [(nil, notes)]
    }

    private func rows(_ notes: [NoteSummary]) -> some View {
        ForEach(notes, id: \.meta.id) { n in
            NoteRow(note: n, showNotebook: browser.selection == .reminders).tag(n.meta.id).contextMenu { menu(n) }
                .draggable(n.meta.id)
        }
    }

    @ViewBuilder private func menu(_ n: NoteSummary) -> some View {
        let m = n.meta
        if m.trashed {
            Button("Restore") { Task { await browser.selectNote(m.id); await browser.restore() } }
        } else {
            if browser.selection == .reminders, let v = n.reminder {
                let act = { (a: ReminderAction) in
                    // Upcoming rows too: Done and Snooze go to the next occurrence.
                    _ = Task { await library.reminders.handle(a, noteId: m.id, key: v.dueKey ?? v.nextKey ?? "") }
                }
                Button("Done") { act(.done) }
                Menu("Snooze") {
                    Button("10 Minutes") { act(.snooze10) }
                    Button("1 Hour") { act(.snooze60) }
                    Button("Tomorrow 09:00") { act(.tomorrow9) }
                }
                Button("Edit Reminder…") { browser.metaSheet = .reminder(m.id) }
                Button("Remove Reminder") { Task { await library.clearReminder(id: m.id) } }
                Divider()
            } else if !m.template {
                Button("Remind Me…") { browser.metaSheet = .reminder(m.id) }
            }
            if !m.template {
                Button("Due Date…") { browser.metaSheet = .due(m.id) }
                Divider()
            }
            Button(m.pinned ? "Unpin" : "Pin") { Task { await browser.selectNote(m.id); await browser.setPinned(!m.pinned) } }
            Button(m.template ? "Stop Using as Template" : "Make Template") { Task { await browser.selectNote(m.id); await browser.setTemplate(!m.template) } }
                .disabled(m.locked)
            Button("Move to Trash") { Task { await browser.selectNote(m.id); await browser.trash() } }
        }
    }
}

struct NoteRow: View {
    let note: NoteSummary
    var showNotebook = false

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 4) {
                if note.meta.pinned { Image(systemName: "pin.fill").font(.caption2).foregroundStyle(.secondary) }
                if note.meta.locked { Image(systemName: "lock.fill").font(.caption2).foregroundStyle(.secondary).accessibilityLabel("Locked") }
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
                if showNotebook { Text(notebookName(note.meta.notebookId, in: library.notebooks) ?? "Inbox") }
            }
            .font(.caption).foregroundStyle(.secondary).lineLimit(1)
            if note.reminder != nil || note.meta.due != nil {
                HStack(spacing: 4) {
                    if note.reminder != nil { ReminderChip(note: note) }
                    DueChip(note: note)
                }
            }
        }
        .padding(.vertical, 3)
    }
}
