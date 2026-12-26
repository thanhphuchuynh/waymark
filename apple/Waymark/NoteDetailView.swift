import QuickLook
import SwiftUI
import WaymarkKit

struct NoteDetailView: View {
    @Bindable var browser: Browser
    @AppStorage("editorFontSize") private var fontSize = 15.0
    @AppStorage("lineWidth") private var lineWidth = LineWidth.wide.rawValue
    @AppStorage("spellcheck") private var spellcheck = true
    @State private var editor = EditorController()

    var body: some View {
        detail
            .quickLookPreview($editor.preview)
            // Never beside a locked note's placeholder.
            .inspector(isPresented: Binding(get: { recorder.state != .idle || (browser.panel != nil && browser.lockedNote == nil) },
                                            set: { if !$0 { browser.panel = nil } })) {
                Group {
                    // A recording under way comes first, whichever note is open.
                    if recorder.state != .idle { RecordingPanel(model: recorder) } else { switch browser.panel {
                    case .image(let hash):
                        if let id = browser.openNote?.meta.id {
                            ImageViewerPanel(browser: browser, editor: editor, noteId: id, hash: hash).id(id + hash)
                        }
                    case .recording(let hash):
                        if let id = browser.openNote?.meta.id {
                            PlaybackPanel(browser: browser, editor: editor, noteId: id, hash: hash,
                                          player: browser.library.audio).id(id + hash)
                        }
                    case nil:
                        EmptyView()
                    } }
                }
                .inspectorColumnWidth(min: 280, ideal: 340, max: 480)
            }
            // A removed reference takes its image off screen.
            .onChange(of: browser.openNote?.body) { _, body in
                if case .image(let hash) = browser.panel, imageRange(hash, in: body ?? "") == nil { browser.panel = nil }
                if case .recording(let hash) = browser.panel, audioRange(hash, in: body ?? "") == nil { browser.panel = nil }
            }
            .alert("Recording", isPresented: Binding(get: { recorder.error != nil && recorder.state == .idle },
                                                     set: { if !$0 { recorder.error = nil } })) {} message: {
                Text(recorder.error ?? "")
            }
            .sheet(item: Binding(get: { browser.lockSheet },
                                 set: { if $0 == nil { Task { await browser.lockSheetDone(false) } } })) { sheet in
                switch sheet {
                case .setUp: SetLockPasswordSheet { ok in Task { await browser.lockSheetDone(ok) } }
                case .unlock: UnlockSheet { ok in Task { await browser.lockSheetDone(ok) } }
                }
            }
            .alert("Locked Notes", isPresented: Binding(get: { browser.lockError != nil }, set: { if !$0 { browser.lockError = nil } })) {} message: {
                Text(browser.lockError ?? "")
            }
            .modifier(ActionAlert())
            // Done, Restore, another note or a lock clears `history`.
            .sheet(item: Binding(get: { browser.history }, set: { if $0 == nil { browser.closeHistory() } })) { model in
                HistorySheet(model: model,
                             title: library.allNotes.first { $0.meta.id == model.noteId }?.meta.title ?? "",
                             browser: browser)
            }
            // Touch ID at once when a locked note is chosen (not when it locks under you).
            .onChange(of: browser.selectedNoteId, initial: true) { _, _ in
                if browser.lockedNote != nil, library.useTouchID { Task { _ = await library.unlockWithBiometrics() } }
            }
    }

    private var recorder: RecordingModel { browser.library.recorder }

    @ViewBuilder private var detail: some View {
        if let locked = browser.lockedNote {
            LockedNoteView(note: locked, browser: browser)
        } else if let note = browser.openNote {
            // Not from `openNote.meta`: another window may have changed the flag.
            let summary = library.allNotes.first { $0.meta.id == note.meta.id }
            let isTemplate = summary?.meta.template == true
            VStack(alignment: .leading, spacing: 0) {
                if isTemplate, summary?.meta.trashed == false, summary?.meta.locked == false {
                    TemplateBar(browser: browser, id: note.meta.id)
                        .frame(maxWidth: LineWidth(rawValue: lineWidth)?.points ?? .infinity)
                        .padding(.horizontal, 24).padding(.top, 18)
                        .frame(maxWidth: .infinity)
                        .layoutPriority(1)   // all its lines before the text takes the rest
                }
                TitleField(note: note, browser: browser)
                    .id(note.meta.id)
                    .frame(maxWidth: LineWidth(rawValue: lineWidth)?.points ?? .infinity)
                    .padding(.horizontal, 24).padding(.top, 18).padding(.bottom, 6)
                    .frame(maxWidth: .infinity)
                if browser.renameBar != nil {
                    RenameBarView(browser: browser)
                        .frame(maxWidth: LineWidth(rawValue: lineWidth)?.points ?? .infinity)
                        .padding(.horizontal, 24).padding(.bottom, 6)
                        // No least height: at the least width its text is a tall column, and the window would grow to hold that.
                        .frame(minHeight: 0).frame(maxWidth: .infinity)
                        .layoutPriority(1)   // all its lines before the text takes the rest
                }
                if let summary, summary.reminder != nil {
                    ReminderChip(note: summary) { Task { await library.clearReminder(id: note.meta.id) } }
                        .onTapGesture { browser.metaSheet = .reminder(note.meta.id) }
                        .accessibilityAction(named: "Edit reminder") { browser.metaSheet = .reminder(note.meta.id) }
                        .help("Edit reminder (⇧⌘R)")
                        .frame(maxWidth: LineWidth(rawValue: lineWidth)?.points ?? .infinity, alignment: .leading)
                        .padding(.horizontal, 24).padding(.bottom, 6)
                        .frame(maxWidth: .infinity)
                }
                if let r = browser.agentReview {
                    AgentBar(review: r, browser: browser, showChanges: $browser.showingChanges)
                        .frame(maxWidth: LineWidth(rawValue: lineWidth)?.points ?? .infinity, alignment: .leading)
                        .padding(.horizontal, 24).padding(.bottom, 6)
                        .frame(maxWidth: .infinity)
                }
                StyledEditor(noteId: note.meta.id, initialText: note.body, reload: browser.pendingReload,
                             agentLines: browser.agentReview?.lines ?? [], fontSize: fontSize,
                             lineWidth: LineWidth(rawValue: lineWidth)?.points, spellcheck: spellcheck,
                             browser: browser, controller: editor, isTemplate: isTemplate)
                    .id(note.meta.id)
            }
            .toolbar { NoteToolbar(note: note.meta, isTemplate: isTemplate, browser: browser, editor: editor) }
            .focusedSceneValue(\.editor, editor)
            .sheet(isPresented: Binding(get: { browser.showingChanges && browser.agentReview != nil },
                                        set: { browser.showingChanges = $0 })) {
                if let r = browser.agentReview { ReviewSheet(review: r, browser: browser) }
            }
            .navigationTitle("")
        } else {
            Text("No note selected").font(.title3).foregroundStyle(.tertiary)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }
}

enum LineWidth: String, CaseIterable, Identifiable {
    case narrow, wide, full
    var id: String { rawValue }
    var label: String { rawValue.capitalized }
    var points: CGFloat? { switch self { case .narrow: 560; case .wide: 640; case .full: nil } }
}

/// The note's title, saved as you type (queued with the body, so quitting keeps it).
/// One per note (`.id`), so a draft can't land in another note.
struct TitleField: View {
    let note: NoteWithVersion
    let browser: Browser
    @State private var title = ""
    /// What an undo, a redo or a word being composed left in the field. AppKit tells the binding
    /// nothing, and assigning it then would throw the redo away: saved at once, the binding put
    /// right on leaving.
    @State private var undone: String?
    /// `focused` stays true in a window that isn't key, whose keyboard another window has.
    @Environment(\.controlActiveState) private var window
    @FocusState private var focused: Bool

    var body: some View {
        TextField(titlePlaceholder, text: $title, axis: .vertical)
            .font(.system(size: 26, weight: .bold))
            .textFieldStyle(.plain)
            .focused($focused)
            .onAppear {
                title = note.meta.title
                // A note just made from a template: typing replaces its title, which AppKit
                // selects when the field takes focus. No stored `TextSelection`: it can crash.
                guard browser.library.takeTitleFocus(note.meta.id) else { return }
                DispatchQueue.main.async { focused = true }
            }
            .onReceive(NotificationCenter.default.publisher(for: .NSUndoManagerDidUndoChange)
                .merge(with: NotificationCenter.default.publisher(for: .NSUndoManagerDidRedoChange),
                       NotificationCenter.default.publisher(for: NSText.didChangeNotification))) { change in
                // The same words typed again after an undo are no change to the binding.
                guard window == .key, let shown = titleFieldText(after: change, in: NSApp.keyWindow?.firstResponder, undone: undone != nil) else { return }
                undone = shown
                browser.queueTitle(shown, for: note.meta.id)
            }
            .onChange(of: focused) { _, now in
                guard !now else { return }
                if let shown = undone { title = shown }
                // Not when the focus goes with the app: the rename isn't over.
                if NSApp.isActive { browser.titleDone(note.meta.id) }
            }
            .onChange(of: title) { _, t in
                undone = nil
                let clean = t.replacingOccurrences(of: "\n", with: " ")
                if clean != t { title = clean; return }
                // Also when it is the saved title again: the letter just taken back can still be on its way there.
                if focused { browser.queueTitle(clean, for: note.meta.id) }
            }
            .onChange(of: note.meta.title) { _, t in if !focused { title = t } }
            // The window closed with the cursor still here.
            .onDisappear { Task { await browser.finishRename() } }
    }
}

struct NoteToolbar: ToolbarContent {
    let note: NoteMeta
    let isTemplate: Bool
    let browser: Browser
    let editor: EditorController
    @State private var tagsOpen = false
    @State private var infoOpen = false

    var body: some ToolbarContent {
        ToolbarItemGroup(placement: .primaryAction) {
            Button { editor.record(in: browser) } label: { Label("Record", systemImage: "mic") }
                .help(RecordingModel.canRecord(in: note) ? "Record (⌥⌘R)" : lockedRecordMessage)
                .disabled(browser.library.recorder.state != .idle || note.trashed || !RecordingModel.canRecord(in: note))

            // A template can't be locked, and has no due date or reminder.
            if isTemplate {
                EmptyView()
            } else if note.locked {
                Button { Task { await browser.library.lockNow() } } label: { Label("Lock Now", systemImage: "lock.fill") }
                    .help("Lock Now (⌃⌘L)")
            } else {
                Button { Task { await browser.lockSelectedNote() } } label: { Label("Lock Note", systemImage: "lock.open") }
                    .help("Lock Note")
            }

            Menu {
                Picker("Status", selection: Binding(get: { note.status }, set: { s in Task { await browser.setStatus(s) } })) {
                    Text("None").tag(NoteStatus?.none)
                    ForEach(NoteStatus.allCases) { s in Label(s.label, systemImage: s.icon).tag(NoteStatus?.some(s)) }
                }
                .pickerStyle(.inline)
            } label: {
                Label { Text(note.status?.label ?? "No status") } icon: {
                    Image(systemName: note.status?.icon ?? "circle").foregroundStyle(note.status?.color ?? .secondary)
                }
                .labelStyle(.titleAndIcon)
            }
            .help("Status")

            if !isTemplate {
                Button { browser.metaSheet = .due(note.id) } label: {
                    Label(note.due.map { dueLabel($0) } ?? "Due Date", systemImage: "calendar").labelStyle(.titleAndIcon)
                }
                .help("Due date (⇧⌥⌘D)")
                .disabled(note.trashed)

                Button { browser.metaSheet = .reminder(note.id) } label: { Label("Remind Me", systemImage: "alarm") }
                    .help("Remind me (⇧⌘R)")
                    .disabled(note.trashed)
            }

            Button { tagsOpen = true } label: {
                Label(note.tags.isEmpty ? "Tags" : note.tags.map { "#\($0)" }.joined(separator: " "), systemImage: "number")
                    .labelStyle(.titleAndIcon)
            }
            .help("Tags")
            .popover(isPresented: $tagsOpen) { TagEditor(tags: note.tags) { t in Task { await browser.setTags(t) } } }

            Button { infoOpen = true } label: { Label("Note info", systemImage: "info.circle") }
                .help("Note info")
                .popover(isPresented: $infoOpen) { NoteInfo(note: note) }

            if let body = browser.openNote?.body, browser.openNotePreviewAllowed {
                ShareLink(item: body, subject: Text(note.title), preview: SharePreview(note.title.isEmpty ? "Untitled" : note.title))
                    .help("Share")
            }

            Menu {
                Button(note.pinned ? "Unpin" : "Pin") { Task { await browser.setPinned(!note.pinned) } }
                MoveMenu(browser: browser)
                Button("Version History…") { browser.showHistory() }
                // As the list has it: `note` is out of date once another window trashed or locked it.
                let now = browser.library.allNotes.first { $0.meta.id == note.id }?.meta ?? note
                if isTemplate {
                    Button("Stop Using as Template") { Task { await browser.setTemplate(false) } }
                        .disabled(now.trashed)
                } else {
                    Button("Make Template") { Task { await browser.setTemplate(true) } }
                        .disabled(now.locked || now.trashed)
                }
                Divider()
                if note.trashed { Button("Restore") { Task { await browser.restore() } } }
                else { Button("Move to Trash") { Task { await browser.trash() } } }
            } label: { Label("More", systemImage: "ellipsis.circle") }
            .help("More")
        }
    }
}

struct MoveMenu: View {
    let browser: Browser
    var body: some View {
        Menu("Move to Notebook") {
            Button("Inbox") { Task { await browser.move(toNotebook: nil) } }
            Divider()
            ForEach(flatNotebooks(library.notebooks), id: \.0.id) { book, depth in
                Button(String(repeating: "   ", count: depth) + book.name) { Task { await browser.move(toNotebook: book.id) } }
            }
        }
    }
}

struct TagEditor: View {
    @State var tags: [String]
    let save: ([String]) -> Void
    @State private var new = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(tags, id: \.self) { t in
                HStack {
                    Text("#\(t)")
                    Spacer()
                    Button { tags.removeAll { $0 == t }; save(tags) } label: { Image(systemName: "xmark.circle.fill") }
                        .buttonStyle(.borderless).help("Remove #\(t)")
                }
            }
            TextField("Add tag", text: $new)
                .onSubmit {
                    let t = new.trimmingCharacters(in: .whitespaces).trimmingCharacters(in: CharacterSet(charactersIn: "#"))
                    if !t.isEmpty, !tags.contains(t) { tags.append(t); save(tags) }
                    new = ""
                }
        }
        .padding(12).frame(width: 220)
    }
}

struct NoteInfo: View {
    let note: NoteMeta
    var body: some View {
        Grid(alignment: .leading, verticalSpacing: 6) {
            GridRow { Text("Created").foregroundStyle(.secondary); Text(date(note.createdAt)) }
            GridRow { Text("Edited").foregroundStyle(.secondary); Text(date(note.updatedAt)) }
            GridRow { Text("Notebook").foregroundStyle(.secondary); Text(notebookName(note.notebookId, in: library.notebooks) ?? "Inbox") }
        }
        .padding(12)
    }
    private func date(_ ms: Int64) -> String {
        Date(timeIntervalSince1970: Double(ms) / 1000).formatted(date: .abbreviated, time: .shortened)
    }
}

/// Says why something asked for failed: in the key window, which is where it was asked.
private struct ActionAlert: ViewModifier {
    @Environment(\.controlActiveState) private var active
    @State private var message: String?

    func body(content: Content) -> some View {
        content
            .onChange(of: library.actionError, initial: true) { claim() }
            .onChange(of: active) { claim() }
            .alert("That didn’t work", isPresented: Binding(get: { message != nil }, set: { if !$0 { message = nil } })) {} message: {
                Text(message ?? "")
            }
    }

    /// One window takes it, so it is shown once.
    private func claim() {
        guard active == .key, let error = library.actionError else { return }
        library.actionError = nil
        message = error
    }
}
