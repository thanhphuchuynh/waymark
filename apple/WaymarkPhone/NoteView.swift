import PhotosUI
import SwiftUI
import WaymarkKit

/// One note: its title and the styled body editor, saved through the browser as the Mac does.
struct NoteView: View {
    let browser: Browser
    let id: String
    /// Shows another note (a tapped wiki link).
    var open: (String) -> Void = { _ in }
    @State private var editor = EditorHandle()

    var body: some View {
        @Bindable var browser = browser
        let library = browser.library
        Group {
            // Before the open note: typing a lock kept from being saved keeps it open, unshown.
            if library.lockedAway.contains(id) {
                LockedNoteView(note: library.allNotes.first { $0.meta.id == id }?.meta, browser: browser)
            } else if let note = browser.openNote, note.meta.id == id {
                VStack(alignment: .leading, spacing: 0) {
                    TitleField(note: note, browser: browser)
                    MetaChips(browser: browser, id: id)
                    if let r = browser.agentReview {
                        AgentBar(review: r) { browser.showingChanges = true }
                    }
                    PhoneEditor(browser: browser, noteId: id, onOpenNote: open, handle: editor)
                }
                .toolbar { NoteToolbar(note: note.meta, browser: browser, editor: editor) }
                .sheet(isPresented: Binding(get: { browser.showingChanges && browser.agentReview != nil },
                                            set: { browser.showingChanges = $0 })) {
                    if let r = browser.agentReview { AgentReviewView(review: r, browser: browser).modifier(PrivacyCover(library: library)) }
                }
                .fullScreenCover(isPresented: Binding(get: { if case .image = browser.panel { true } else { false } },
                                                      set: { if !$0 { browser.panel = nil } })) {
                    if case .image(let hash) = browser.panel { ImageViewer(browser: browser, noteId: id, hash: hash).modifier(PrivacyCover(library: library)) }
                }
                .sheet(isPresented: Binding(get: { if case .recording = browser.panel { true } else { false } },
                                            set: { if !$0 { browser.panel = nil } })) {
                    if case .recording(let hash) = browser.panel {
                        PlaybackSheet(browser: browser, editor: editor, noteId: id, hash: hash, player: browser.library.audio)
                            .modifier(PrivacyCover(library: library))   // a modal is above the window's cover
                    }
                }
                // A removed reference takes its recording off screen.
                .onChange(of: note.body) { _, body in
                    if case .recording(let hash) = browser.panel, audioRange(hash, in: body) == nil { browser.panel = nil }
                }
            } else {
                ProgressView()
            }
        }
        .navigationBarTitleDisplayMode(.inline)
        .sheet(item: Binding(get: { browser.lockSheet },
                             set: { if $0 == nil { Task { await browser.lockSheetDone(false) } } })) { sheet in
            switch sheet {
            case .setUp: SetLockPasswordSheet(library: library) { ok in Task { await browser.lockSheetDone(ok) } }
            case .unlock: UnlockSheet(library: library) { ok in Task { await browser.lockSheetDone(ok) } }
            }
        }
        .alert("Locked Notes", isPresented: Binding(get: { browser.lockError != nil }, set: { if !$0 { browser.lockError = nil } })) {} message: {
            Text(browser.lockError ?? "")
        }
        .task(id: id) {
            if browser.selectedNoteId != id { await browser.selectNote(id) }
            // Face ID at once when a locked note is opened (not when it locks under you).
            if library.lockedAway.contains(id), library.useTouchID { _ = await library.unlockWithBiometrics() }
        }
    }
}

/// The note's title, saved as you type. Seeded once: a second appear (a cancelled swipe back)
/// mustn't put an older title over typing.
private struct TitleField: View {
    let note: NoteWithVersion
    let browser: Browser
    @State private var title = ""
    @State private var seeded = false
    @FocusState private var focused: Bool

    var body: some View {
        TextField("Untitled", text: $title)
            .font(.title.bold())
            .focused($focused)
            .accessibilityIdentifier("title")
            .padding(.horizontal)
            .onChange(of: title) { _, t in
                // Also when it is the saved title again: the letter just taken back can still be on its way there.
                if focused { browser.queueTitle(t, for: note.meta.id) }
            }
            .onChange(of: note.meta.title) { _, t in if !focused { title = t } }
            .onAppear {
                guard !seeded else { return }
                seeded = true
                title = note.meta.title
                if note.meta.title.isEmpty && note.body.isEmpty { focused = true }
            }
    }
}

/// The reminder and due date under the title: a tap edits, × removes. Read-only in the Trash.
private struct MetaChips: View {
    let browser: Browser
    let id: String

    var body: some View {
        let library = browser.library
        if let n = library.allNotes.first(where: { $0.meta.id == id }), n.reminder != nil || n.meta.due != nil {
            let live = !n.meta.trashed
            HStack(spacing: 8) {
                if n.reminder != nil {
                    target(ReminderChip(note: n, onRemove: live ? { Task { await library.clearReminder(id: id) } } : nil),
                           "reminder-chip", live ? .reminder(id) : nil, "Edit reminder")
                }
                if n.meta.due != nil {
                    target(DueChip(note: n, onRemove: live ? { Task { await library.setDue(id: id, date: nil, remind: nil) } } : nil),
                           "due-chip", live ? .due(id) : nil, "Edit due date")
                }
            }
            .padding(.horizontal)
        }
    }

    /// A 44 pt target around the chip (the capsule keeps its size) that opens `sheet`.
    @ViewBuilder private func target(_ chip: some View, _ identifier: String, _ sheet: MetaSheet?, _ action: String) -> some View {
        let sized = chip.frame(minWidth: 44, minHeight: 44).contentShape(Rectangle())
        Group {
            if let sheet {
                sized.onTapGesture { browser.metaSheet = sheet }
                    .accessibilityAction(named: action) { browser.metaSheet = sheet }
            } else {
                sized
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier(identifier)
    }
}

/// Status, and a More menu with tags, notebook, pin, info and trash (the Mac's toolbar).
private struct NoteToolbar: ToolbarContent {
    let note: NoteMeta
    let browser: Browser
    let editor: EditorHandle
    @Environment(\.dismiss) private var dismiss
    @State private var photosOpen = false
    @State private var photos: [PhotosPickerItem] = []
    @State private var tagsOpen = false
    @State private var infoOpen = false

    var body: some ToolbarContent {
        ToolbarItemGroup(placement: .primaryAction) {
            Menu {
                Picker("Status", selection: Binding(get: { note.status }, set: { s in Task { await browser.setStatus(s) } })) {
                    Text("None").tag(NoteStatus?.none)
                    ForEach(noteStatuses, id: \.self) { s in Label(s.label, systemImage: s.icon).tag(NoteStatus?.some(s)) }
                }
            } label: {
                Label(note.status?.label ?? "No status", systemImage: note.status?.icon ?? "circle")
                    .foregroundStyle(note.status?.color ?? .secondary)
            }
            .accessibilityLabel("Status")

            Menu {
                Button(note.pinned ? "Unpin" : "Pin", systemImage: note.pinned ? "pin.slash" : "pin") {
                    Task { await browser.setPinned(!note.pinned) }
                }
                Button("Tags…", systemImage: "number") { tagsOpen = true }
                if !note.trashed {
                    Button("Remind Me…", systemImage: "alarm") { browser.metaSheet = .reminder(note.id) }
                    Button("Due Date…", systemImage: "calendar") { browser.metaSheet = .due(note.id) }
                }
                Button("Add Photo", systemImage: "photo") { photosOpen = true }
                Menu("Move to Notebook", systemImage: "folder") {
                    Button("Inbox") { Task { await browser.move(toNotebook: nil) } }
                    ForEach(flatNotebooks(browser.library.notebooks), id: \.0.id) { book, depth in
                        Button(String(repeating: "   ", count: depth) + book.name) { Task { await browser.move(toNotebook: book.id) } }
                    }
                }
                Button("Note Info", systemImage: "info.circle") { infoOpen = true }
                Divider()
                if note.locked {
                    Button("Lock Now", systemImage: "lock.fill") { Task { await browser.library.lockNow() } }
                    Button("Remove Lock", systemImage: "lock.open") { Task { await browser.removeLockFromSelectedNote() } }
                } else if !note.trashed {
                    Button("Lock Note", systemImage: "lock") { Task { await browser.lockSelectedNote() } }
                }
                Divider()
                if note.trashed {
                    Button("Restore", systemImage: "arrow.uturn.backward") { Task { await browser.restore() } }
                } else {
                    Button("Move to Trash", systemImage: "trash", role: .destructive) {
                        Task { await browser.trash(); dismiss() }
                    }
                }
            } label: { Label("More", systemImage: "ellipsis.circle") }
            .sheet(isPresented: $tagsOpen) { TagEditor(tags: note.tags) { t in Task { await browser.setTags(t) } } }
            .sheet(isPresented: $infoOpen) { NoteInfo(note: note, books: browser.library.notebooks) }
            // JPEG rather than HEIC: every Waymark app can show it.
            .photosPicker(isPresented: $photosOpen, selection: $photos, matching: .images, preferredItemEncoding: .compatible)
            .onChange(of: photos) { _, items in
                guard !items.isEmpty else { return }
                photos = []
                Task {
                    var data: [Data] = []
                    for i in items { if let d = try? await i.loadTransferable(type: Data.self) { data.append(d) } }
                    editor.insertImages(data)
                }
            }
        }
    }
}

private struct TagEditor: View {
    @State var tags: [String]
    let save: ([String]) -> Void
    @State private var new = ""
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                ForEach(tags, id: \.self) { Text("#\($0)") }
                    .onDelete { tags.remove(atOffsets: $0); save(tags) }
                TextField("Add tag", text: $new)
                    .textInputAutocapitalization(.never)
                    .onSubmit {
                        let t = new.trimmingCharacters(in: .whitespaces).trimmingCharacters(in: CharacterSet(charactersIn: "#"))
                        if !t.isEmpty, !tags.contains(t) { tags.append(t); save(tags) }
                        new = ""
                    }
            }
            .navigationTitle("Tags")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { Button("Done") { dismiss() } }
        }
        .presentationDetents([.medium, .large])
    }
}

private struct NoteInfo: View {
    let note: NoteMeta
    let books: [Notebook]
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                LabeledContent("Created", value: date(note.createdAt))
                LabeledContent("Edited", value: date(note.updatedAt))
                LabeledContent("Notebook", value: flatNotebooks(books).first { $0.0.id == note.notebookId }?.0.name ?? "Inbox")
            }
            .navigationTitle("Note Info")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { Button("Done") { dismiss() } }
        }
        .presentationDetents([.medium])
    }

    private func date(_ ms: Int64) -> String {
        Date(timeIntervalSince1970: Double(ms) / 1000).formatted(date: .abbreviated, time: .shortened)
    }
}
