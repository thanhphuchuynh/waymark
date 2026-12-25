import SwiftUI
import WaymarkKit

struct SidebarView: View {
    @Bindable var browser: Browser
    @State private var naming: NotebookPrompt?
    @State private var deleting: Notebook?

    var body: some View {
        List(selection: Binding(get: { browser.selection }, set: { item in
            if let item { Task { await browser.select(item) } }
        })) {
            Section("Library") {
                row(.allNotes, "All Notes", "tray.full")
                row(.inbox, "Inbox", "tray").noteDrop(.inbox, browser)
                Label { Text("Edited by agents") } icon: { Image(systemName: "sparkle").foregroundStyle(Accent.current) }
                    .badge(library.count(.agents)).tag(SidebarItem.agents)
                let reminders = library.reminderBadge
                Label { Text("Reminders") } icon: { Image(systemName: "alarm").foregroundStyle(.secondary) }
                    .badge(reminders.count)
                    .badgeProminence(reminders.overdue ? .increased : .standard)   // red when anything is overdue
                    .tag(SidebarItem.reminders)
            }
            Section {
                Text(library.agentsSeePersonal ? "Agents can see Personal" : "Agents can't see Personal")
                    .font(.caption).foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
                    .notebookDrop(personal: true)
                    .contextMenu { newPersonalNotebook }
                notebookTree(personalNotebooks(library.notebooks), personal: true)
            } header: {
                Text("Personal")
                    .frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
                    .notebookDrop(personal: true)
                    .contextMenu { newPersonalNotebook }
            }
            Section {
                notebookTree(workNotebooks(library.notebooks), personal: false)
            } header: {
                HStack {
                    Text("Notebooks")
                    Spacer()
                    Button { naming = NotebookPrompt(parent: nil) } label: { Image(systemName: "plus") }
                        .buttonStyle(.borderless).help("New notebook")
                }
                .contentShape(Rectangle())
                .notebookDrop(personal: false)
            }
            Section("Statuses") {
                ForEach(NoteStatus.allCases) { s in
                    Label { Text(s.label) } icon: { Image(systemName: s.icon).foregroundStyle(s.color) }
                        .badge(library.count(.status(s))).tag(SidebarItem.status(s))
                        .noteDrop(.status(s), browser)
                }
            }
            if !library.tags.isEmpty {
                Section("Tags") {
                    ForEach(library.tags, id: \.name) { t in
                        Label { Text("#\(t.name)") } icon: { Image(systemName: "number").foregroundStyle(.secondary) }.badge(library.count(.tag(t.name))).tag(SidebarItem.tag(t.name))
                    }
                }
            }
            Section {
                row(.trash, "Trash", "trash").noteDrop(.trash, browser)
            }
        }
        .listStyle(.sidebar)
        .safeAreaInset(edge: .bottom) { SyncStatusView().padding(10) }
        .alert(naming?.title ?? "", isPresented: Binding(get: { naming != nil }, set: { if !$0 { naming = nil } })) {
            TextField("Name", text: Binding(get: { naming?.name ?? "" }, set: { naming?.name = $0 }))
            Button(naming?.renaming == nil ? "Create" : "Rename") { commit() }
            Button("Cancel", role: .cancel) {}
        }
        .confirmationDialog(deleting.map { "Delete “\($0.name)”?" } ?? "", isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } })) {
            Button("Delete", role: .destructive) {
                if let b = deleting { Task { await library.deleteNotebook(id: b.id); await browser.select(.allNotes) } }
            }
        } message: {
            if let b = deleting {
                let n = noteCount(in: b.id, books: library.notebooks, notes: library.allNotes)
                Text(n == 1 ? "Its 1 note moves to Trash." : "Its \(n) notes move to Trash, including those in notebooks inside it.")
            }
        }
    }

    private var newPersonalNotebook: some View {
        Button("New Notebook") { naming = NotebookPrompt(parent: nil, personal: true) }
    }

    /// A section's notebooks. A row takes notes, and notebooks from the other section.
    private func notebookTree(_ books: [Notebook], personal: Bool) -> some View {
        OutlineGroup(books, children: \.childList) { book in
            Label { Text(book.name) } icon: { Image(systemName: "folder").foregroundStyle(.secondary) }
                .badge(library.count(.notebook(book.id)))
                .tag(SidebarItem.notebook(book.id))
                .draggable(book.id)
                .notebookDrop(personal: personal) { id in await browser.move(note: id, to: .notebook(book.id)) }
                .contextMenu {
                    Button("New Notebook Inside…") { naming = NotebookPrompt(parent: book.id) }
                    Button("Rename…") { naming = NotebookPrompt(renaming: book) }
                    Divider()
                    Button("Delete…", role: .destructive) { deleting = book }
                }
        }
    }

    private func row(_ item: SidebarItem, _ title: String, _ icon: String) -> some View {
        Label { Text(title) } icon: { Image(systemName: icon).foregroundStyle(.secondary) }.badge(library.count(item)).tag(item)
    }

    private func commit() {
        guard let p = naming else { return }
        let name = p.name.trimmingCharacters(in: .whitespaces)
        guard !name.isEmpty else { return }
        Task {
            if let b = p.renaming { await library.renameNotebook(id: b.id, name: name) }
            else { await library.createNotebook(name: name, parent: p.parent, personal: p.personal) }
        }
    }
}

struct NotebookPrompt {
    var parent: String?
    var renaming: Notebook?
    var name = ""
    var personal = false
    init(parent: String?, personal: Bool = false) { (self.parent, self.personal) = (parent, personal) }
    init(renaming: Notebook) { self.renaming = renaming; name = renaming.name }
    var title: String { renaming == nil ? "New Notebook" : "Rename Notebook" }
}

/// The sync line at the bottom of the sidebar.
struct SyncStatusView: View {
    @Environment(\.openSettings) private var openSettings
    @State private var unlocking = false

    var body: some View {
        TimelineView(.periodic(from: .now, by: 30)) { context in
            let folderExists = library.sync?.folder.map { FileManager.default.fileExists(atPath: $0) } ?? true
            let line = syncLine(library.sync, folderExists: folderExists, syncing: library.syncing, now: context.date)
            HStack(alignment: .top, spacing: 8) {
                Circle().fill(color(line.tone)).frame(width: 7, height: 7).padding(.top, 5)
                VStack(alignment: .leading, spacing: 1) {
                    Text(line.title).font(.caption.weight(.medium))
                    Text(line.detail).font(.caption2).foregroundStyle(.secondary).lineLimit(2)
                    if let action = line.action { actionButton(action) }
                }
                Spacer(minLength: 0)
            }
        }
        .sheet(isPresented: $unlocking) { UnlockView(folder: library.sync?.folder ?? "") }
    }

    @ViewBuilder private func actionButton(_ a: SyncLine.Action) -> some View {
        switch a {
        case .setUp: Button("Set up sync…") { openSettings() }.buttonStyle(.link).font(.caption2)
        case .unlock: Button("Unlock…") { unlocking = true }.buttonStyle(.link).font(.caption2)
        case .locate, .details: Button(a == .locate ? "Locate…" : "Details…") { openSettings() }.buttonStyle(.link).font(.caption2)
        }
    }

    private func color(_ t: SyncLine.Tone) -> Color {
        switch t {
        case .ok: Color(hex: 0x34a77d)
        case .busy: Color(light: 0x2f7fd0, dark: 0x5aa9f0)
        case .warning: .orange
        case .error: .red
        case .off: .secondary
        }
    }
}

extension View {
    /// A notebook dragged in from the other section moves to the top of this one, or out of it.
    /// Any other id is a note's, for `note`; with none, notes aren't taken.
    func notebookDrop(personal: Bool, note: ((String) async -> Void)? = nil) -> some View {
        dropDestination(for: String.self) { ids, _ in
            var taken = false
            for id in ids {
                if let book = findNotebook(id, in: library.notebooks) {
                    guard book.personal != personal else { continue }
                    Task { await library.setNotebookPersonal(id, personal) }
                } else if let note {
                    Task { await note(id) }
                } else { continue }
                taken = true
            }
            return taken
        }
    }

    /// Accepts notes dragged from the list (their ids): moves, sets the status or trashes them.
    func noteDrop(_ target: SidebarItem, _ browser: Browser) -> some View {
        dropDestination(for: String.self) { ids, _ in
            Task { for id in ids { await browser.move(note: id, to: target) } }
            return !ids.isEmpty
        }
    }
}
