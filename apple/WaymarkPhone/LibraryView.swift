import SwiftUI
import WaymarkKit

enum Route: Hashable {
    case list(SidebarItem)
    case note(String)
}

/// Screen 1: the large "Waymark" title, search across all notes, and the lists to open.
struct LibraryView: View {
    let library: Library
    @State private var browser: Browser
    @State private var path: [Route] = []
    @State private var search = ""
    @State private var naming: (parent: String?, name: String, personal: Bool)?
    @State private var settings = false

    init(library: Library) {
        self.library = library
        _browser = State(initialValue: Browser(library: library))
    }

    var body: some View {
        NavigationStack(path: $path) {
            List {
                if !search.isEmpty {
                    NotesSection(browser: browser)
                } else {
                    Section("Library") {
                        row(.inbox, "Inbox", "tray")
                        row(.agents, "Edited by agents", "sparkle", tint: agentAmber)
                        remindersRow
                        row(.trash, "Trash", "trash")
                    }
                    Section("Personal") {
                        Text(library.agentsSeePersonal ? "Agents can see Personal" : "Agents can't see Personal")
                            .font(.footnote).foregroundStyle(.secondary)
                        notebookRows(personalNotebooks(library.notebooks))
                        Button("New Notebook", systemImage: "folder.badge.plus") { naming = (nil, "", true) }
                    }
                    let work = workNotebooks(library.notebooks)
                    if !work.isEmpty {
                        Section("Notebooks") { notebookRows(work) }
                    }
                    Section("Statuses") {
                        ForEach(noteStatuses, id: \.self) { s in row(.status(s), s.label, s.icon, tint: s.color) }
                    }
                }
            }
            .navigationTitle("Waymark")
            .overlay { if !search.isEmpty { NoteListState(browser: browser, name: SidebarItem.allNotes.title(in: library)) } }
            .searchable(text: $search, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search all notes")
            .onChange(of: search) { _, q in Task { await browser.select(.allNotes); await browser.setQuery(q) } }
            // Coming back from a list: search everything again.
            .onAppear { Task { await browser.select(.allNotes); await browser.setQuery(search) } }
            .refreshable { await library.refresh() }
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    Button("Settings", systemImage: "gearshape") { settings = true }
                        .disabled(recorder.state != .idle)   // its sheet can't show over the recording's
                }
                ToolbarItem(placement: .primaryAction) {
                    Button("New Notebook", systemImage: "folder.badge.plus") { naming = (nil, "", false) }
                }
                ToolbarItemGroup(placement: .bottomBar) {
                    SyncLineView(library: library)
                    Spacer()
                    NewNoteButton {
                        await browser.select(.inbox)
                        await browser.createNote()
                        if let id = browser.selectedNoteId { path = [.list(.inbox), .note(id)] }
                    }
                }
            }
            .navigationDestination(for: Route.self) { r in
                switch r {
                case .list(let item): NoteListView(browser: browser, item: item, path: $path)
                case .note(let id): NoteView(browser: browser, id: id) { path.append(.note($0)) }
                }
            }
            .alert("New Notebook", isPresented: Binding(get: { naming != nil }, set: { if !$0 { naming = nil } })) {
                TextField("Name", text: Binding(get: { naming?.name ?? "" }, set: { naming?.name = $0 }))
                Button("Create") {
                    guard let n = naming else { return }
                    let name = n.name.trimmingCharacters(in: .whitespaces)
                    if !name.isEmpty { Task { await library.createNotebook(name: name, parent: n.parent, personal: n.personal) } }
                }
                Button("Cancel", role: .cancel) {}
            }
            .sheet(isPresented: $settings) { SettingsView(library: library) }
            .sheet(item: $browser.metaSheet) { ReminderSheet(sheet: $0, library: library) }
            // A notification was opened: its note, or the Reminders list for the missed summary.
            .onChange(of: library.openRequest, initial: true) { _, id in
                guard let id else { return }
                library.openRequest = nil
                path.append(.note(id))
            }
            .onChange(of: library.openReminders, initial: true) { _, open in
                guard open else { return }
                library.openReminders = false
                path = [.list(.reminders)]
            }
            // A key from the Join screen; Settings shows its own while it's open.
            .recoveryKeySheet(library, shown: !settings)
            // Here, not on the note: the recording goes on whichever screen is showing.
            .sheet(isPresented: Binding(get: { recorder.state != .idle || recorder.error != nil },
                                        set: { if !$0 { recorder.error = nil } })) {
                RecordingSheet(model: recorder)
            }
        }
    }

    private var recorder: RecordingModel { library.recorder }

    /// A section's notebooks; a top-level one moves between Personal and Notebooks.
    private func notebookRows(_ books: [Notebook]) -> some View {
        ForEach(flatNotebooks(books), id: \.0.id) { book, depth in
            row(.notebook(book.id), book.name, "folder")
                .padding(.leading, CGFloat(depth) * 20)
                .contextMenu {
                    Button("New Notebook Inside…", systemImage: "folder.badge.plus") { naming = (book.id, "", false) }
                    if depth == 0 {
                        Button(book.personal ? "Move to Notebooks" : "Move to Personal", systemImage: book.personal ? "folder" : "person") {
                            Task { await library.setNotebookPersonal(book.id, !book.personal) }
                        }
                    }
                }
        }
    }

    /// Overdue plus today's, red when anything is overdue.
    private var remindersRow: some View {
        let badge = library.reminderBadge
        return NavigationLink(value: Route.list(.reminders)) {
            Label { Text("Reminders") } icon: { Image(systemName: "alarm").foregroundStyle(.red) }
                .badge(badge.count)
                .badgeProminence(badge.overdue ? .increased : .standard)
        }
    }

    private func row(_ item: SidebarItem, _ title: String, _ icon: String, tint: Color = .secondary) -> some View {
        NavigationLink(value: Route.list(item)) {
            Label { Text(title) } icon: { Image(systemName: icon).foregroundStyle(tint) }
                .badge(library.count(item))
        }
    }
}

/// The sync line in the Library's bottom bar.
struct SyncLineView: View {
    let library: Library
    var body: some View {
        TimelineView(.periodic(from: .now, by: 30)) { c in
            let line = syncLine(library.sync, folderExists: true, syncing: library.syncing, now: c.date)
            VStack(alignment: .leading, spacing: 0) {
                Text(line.title).font(.caption.weight(.medium))
                Text(line.detail).font(.caption2).foregroundStyle(.secondary).lineLimit(1)
            }
        }
    }
}

struct NewNoteButton: View {
    let action: @MainActor () async -> Void
    var body: some View {
        Button("New Note", systemImage: "square.and.pencil") { Task { await action() } }
    }
}

// ponytail: copies of the Mac's Style.swift helpers (AppKit there); move both into WaymarkKit if a third copy appears.
let noteStatuses: [NoteStatus] = [.active, .onHold, .completed, .dropped]
let agentAmber = Color(red: 0xF2 / 255, green: 0xA9 / 255, blue: 0x3B / 255)

extension NoteStatus {
    var label: String {
        switch self {
        case .active: "Active"
        case .onHold: "On hold"
        case .completed: "Completed"
        case .dropped: "Dropped"
        }
    }
    var color: Color {
        switch self {
        case .active: .blue
        case .onHold: .purple
        case .completed: .green
        case .dropped: .secondary
        }
    }
    var icon: String {
        switch self {
        case .active: "circle.dotted.circle"
        case .onHold: "pause.circle"
        case .completed: "checkmark.circle"
        case .dropped: "xmark.circle"
        }
    }
}

func flatNotebooks(_ books: [Notebook], depth: Int = 0) -> [(Notebook, Int)] {
    books.flatMap { [($0, depth)] + flatNotebooks($0.children, depth: depth + 1) }
}

@MainActor extension SidebarItem {
    func title(in library: Library) -> String {
        switch self {
        case .allNotes: "All Notes"
        case .inbox: "Inbox"
        case .agents: "Edited by agents"
        case .reminders: "Reminders"
        case .notebook(let id): flatNotebooks(library.notebooks).first { $0.0.id == id }?.0.name ?? "Notebook"
        case .status(let s): s.label
        case .tag(let t): "#\(t)"
        case .templates: "Templates"
        case .trash: "Trash"
        }
    }
}
