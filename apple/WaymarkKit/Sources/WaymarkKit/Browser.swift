import Foundation
import ImageIO
import Observation
import UniformTypeIdentifiers
#if os(macOS)
import AppKit
#endif

/// One window's view of the library: what's selected, searched and open.
@Observable @MainActor
public final class Browser {
    /// New text for the open note, offered to the editor. The editor takes it only if it still
    /// shows `from` (nothing typed since); otherwise it declines and the offer comes again later.
    public struct Reload: Equatable, Sendable {
        public let id: String
        public let from: String
        public let text: String
        let version: String
    }

    public let library: Library
    public var selection: SidebarItem = .allNotes {
        didSet {
            // A search belongs to the list it was made for: a new list searches again.
            guard selection != oldValue else { return }
            searchTask?.cancel()
            searchResults = []
            guard !query.trimmingCharacters(in: .whitespaces).isEmpty else { return }
            searchAll = false
            search()
        }
    }
    public private(set) var query = ""
    /// The search field's text (the list searches when it changes).
    public var searchText = ""
    /// The right panel: an image or a recording of the open note.
    public var panel: SidePanel?
    public var searchAll = false
    public var sort: NoteSort {
        didSet { defaults.set(sort.rawValue, forKey: "sort") }
    }
    /// Group by Due Date: the list shows `dueSections(visibleNotes)`.
    public var groupByDue: Bool {
        didSet { defaults.set(groupByDue, forKey: "groupByDue") }
    }
    public private(set) var selectedNoteId: String?
    public private(set) var openNote: NoteWithVersion?
    public private(set) var pendingReload: Reload?
    /// The open note's unreviewed agent edits; `nil` when there are none.
    public private(set) var agentReview: AgentReview?
    /// What points at the open note.
    public private(set) var links = NoteLinks()
    /// The backlinks section is expanded.
    public var backlinksOpen = true
    /// Non-nil while the open note's Version History is open.
    public private(set) var history: HistoryModel?
    /// The review sheet is open (the agent bar and Note › Show Changes open it).
    public var showingChanges = false
    /// The Mac's import sheet (File › Import…).
    public var showingImport = false
    /// The reminder or due date panel, for the note it names.
    public var metaSheet: MetaSheet?
    /// The lock's set-up or password sheet, which Lock Note, Remove Lock or a locked note asked for.
    public var lockSheet: LockSheet?
    /// Why Lock Note or Remove Lock failed.
    public var lockError: String?
    @ObservationIgnored private var afterLockSheet: (@MainActor () async throws -> Void)?
    private var searchResults: [NoteSummary] = []

    @ObservationIgnored private let defaults: UserDefaults
    /// Per note: the text the core has from this window, and its version.
    @ObservationIgnored private var sent: [String: String] = [:]
    @ObservationIgnored private var versions: [String: String] = [:]
    /// Per note: the newest text typed here, saved or still queued.
    @ObservationIgnored private var typed: [String: String] = [:]
    /// Notes changed elsewhere while this window was typing in them: offer a reload after the next save.
    @ObservationIgnored private var stale: Set<String> = []
    @ObservationIgnored private var failedSaves: Set<String> = []
    @ObservationIgnored private var lastTyped = Date.distantPast
    @ObservationIgnored private var queue: Task<Void, Never>?
    @ObservationIgnored private(set) var searchTask: Task<Void, Never>?
    /// How often the core was searched (for tests).
    @ObservationIgnored private(set) var searches = 0
    @ObservationIgnored private var listRefresh: Task<Void, Never>?
    /// The entries of the new-note menu being made, and the one asked for last.
    @ObservationIgnored private var making: Set<String> = []
    @ObservationIgnored private var wanted = ""
    /// Calls of `selectNote`, and the last one's note: counted as asked, before it waits for saves.
    @ObservationIgnored private var picks = 0
    @ObservationIgnored private var picked: String?

    /// The newest load of `links`, and it again while it hasn't started.
    @ObservationIgnored private(set) var linksTask: Task<Void, Never>?
    @ObservationIgnored private var linksWaiting: Task<Void, Never>?
    /// The notes as `links` were last asked for; nil to ask again at the next refresh.
    @ObservationIgnored private var linksStamp: [String: NoteMeta]?
    /// How often the core was asked (for tests).
    @ObservationIgnored private(set) var linkLoads = 0
    /// When the newly selected note's links may be asked for.
    @ObservationIgnored private var linksDue = ContinuousClock.now
    /// How long a note stays selected before they are (longer in a test on a busy Mac).
    @ObservationIgnored var linksDelay = Duration.milliseconds(250)
    /// Notes whose mention is being made a link.
    @ObservationIgnored private var linking: Set<String> = []
    /// The last history closed, while a view still has it.
    @ObservationIgnored private weak var closedHistory: HistoryModel?
    /// Deleted elsewhere with text of it here: whether each was locked.
    @ObservationIgnored private var deleted: [String: Bool] = [:]
    /// The edit time of the note whose history is open, as last loaded; nil to load again.
    @ObservationIgnored private var historyAt: Int64?

    /// The question after a rename in this window, then what Update Links did.
    public private(set) var renameBar: RenameBar? { didSet { showBar() } }
    /// `renameBar` as the window shows it: see `isPressing`. While that is still the one about another note, its
    /// buttons don't answer the new one.
    public private(set) var shownBar: RenameBar?
    @ObservationIgnored private var showsLater = false
    /// When the last press of the mouse in the note's text ended.
    @ObservationIgnored private var pressEnd = -TimeInterval.infinity
    /// How long Undo shows (shorter in tests).
    @ObservationIgnored var undoShown = Duration.seconds(10)
    /// Per note whose title was typed here: the title from before that, which links may still
    /// say, and the last change's number.
    @ObservationIgnored private var renamedFrom: [String: (title: String, change: Int)] = [:]
    @ObservationIgnored private var titleChanges = 0
    @ObservationIgnored private var renames: Task<Void, Never>?

    public init(library: Library, defaults: UserDefaults = .standard) {
        self.library = library
        self.defaults = defaults
        sort = NoteSort(rawValue: defaults.string(forKey: "sort") ?? "") ?? .edited
        groupByDue = defaults.bool(forKey: "groupByDue")
        library.register(self)
    }

    public var visibleNotes: [NoteSummary] {
        let ids: Set<String> = if case .notebook(let id) = selection { descendantIds(of: id, in: library.notebooks) } else { [] }
        if query.trimmingCharacters(in: .whitespaces).isEmpty {
            // In the order of its groups.
            if selection == .reminders { return library.reminderGroups().flatMap(\.1) }
            if selection == .templates { return library.templates }
            return sorted(library.allNotes.filter { matches($0.meta, selection, descendants: ids) }, by: sort)
        }
        // Search results keep their ranking.
        // Everything found shows in All Notes, so a typed `template:yes` works.
        let all = searchAll || selection == .allNotes
        return searchResults.filter { all ? !$0.meta.trashed : matches($0.meta, selection, descendants: ids) }
    }

    public func select(_ item: SidebarItem) async {
        selection = item
    }

    public func setQuery(_ q: String) async {
        query = q
        await search().value
    }

    @discardableResult
    private func search() -> Task<Void, Never> {
        let q = query
        searchTask?.cancel()
        let task = Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(150))
            guard !Task.isCancelled else { return }
            // Scope in the core too: its results are capped, so filtering afterwards could miss matches.
            let scoped = searchAll ? q : q + scope()
            searches += 1
            let found = (try? await library.run { try $0.search(query: scoped) }) ?? []
            if !Task.isCancelled { searchResults = found }
        }
        searchTask = task
        return task
    }

    /// "Search all notebooks": widen the current search.
    public func searchEverywhere() async {
        searchAll = true
        await setQuery(query)
    }

    private func scope() -> String {
        switch selection {
        case .notebook(let id): notebookName(id).map { " book:\"\($0)\"" } ?? ""
        case .tag(let t): " tag:\"\(t)\""
        case .status(let s): " status:" + (s == .onHold ? "on_hold" : "\(s)")
        case .reminders: " remind:any"
        case .templates: " template:yes"
        default: ""
        }
    }

    private func notebookName(_ id: String) -> String? {
        func find(_ list: [Notebook]) -> String? {
            for b in list { if b.id == id { return b.name }; if let n = find(b.children) { return n } }
            return nil
        }
        return find(library.notebooks)
    }

    public func selectNote(_ id: String?) async {
        picks += 1
        picked = id
        await flush()
        // Once the other note shows: until then the title can still be typed in.
        let left = selectedNoteId
        defer { if let left, left != id { titleDone(left) } }
        if id != selectedNoteId {
            (panel, links, linksStamp) = (nil, NoteLinks(), nil)
            // Going through a list asks once, for the note it stops on: a mentions scan holds
            // the vault, and the next note would wait behind it.
            linksDue = .now + linksDelay
        }
        closeHistory()
        selectedNoteId = id
        pendingReload = nil
        agentReview = nil
        guard let id else { openNote = nil; return }
        let n: NoteWithVersion
        do { n = try await library.run { try $0.note(id: id) } } catch {
            openNote = nil
            // Its file can't be read: the list says so once it has `unreadable` anew.
            switch error as? WaymarkError {
            case .Invalid, .Io: await library.refresh()
            default: break
            }
            return
        }
        guard id == selectedNoteId else { return }
        openNote = n
        sent[id] = n.body
        typed[id] = nil
        versions[id] = n.version
        stale.remove(id)
        await loadReview(id)
        reloadLinks()   // not waited for: the note shows first
    }

    /// A new note in the selected notebook (or unfiled), selected. In Templates, a new template.
    public func createNote() async {
        let book = selectedNotebook
        let template = selection == .templates
        _ = await make(template ? "template" : "blank") {
            await self.flush()
            do {
                let m = try await self.library.run { s in
                    let m = try s.createNote(notebookId: book)
                    return template ? try s.setTemplate(id: m.id, on: true) : m
                }
                self.library.markStarted()
                await self.library.refresh()
                return m.id
            } catch {
                self.library.report(error)
                return nil
            }
        } show: { id in
            let ids = book.map { descendantIds(of: $0, in: self.library.notebooks) } ?? []
            if let m = self.library.allNotes.first(where: { $0.meta.id == id })?.meta, !matches(m, self.selection, descendants: ids) {
                self.selection = .allNotes
            }
            await self.selectNote(id)
        }
    }

    // MARK: Templates

    /// Selects the note, in a list that has it.
    public func show(_ id: String) async {
        if !visibleNotes.contains(where: { $0.meta.id == id }) {
            (query, searchText, searchAll) = ("", "", false)
            if !visibleNotes.contains(where: { $0.meta.id == id }),
               let m = library.allNotes.first(where: { $0.meta.id == id })?.meta {
                selection = m.trashed ? .trash : m.template ? .templates : .allNotes
            }
        }
        await selectNote(id)
    }

    private var selectedNotebook: String? { if case .notebook(let id) = selection { id } else { nil } }

    /// As the core counts it: one that isn't here may be Personal. No notebook isn't.
    func isPersonal(_ notebook: String?) -> Bool {
        notebook.map { findNotebook($0, in: library.notebooks)?.personal ?? true } ?? false
    }

    /// The new note's id, once it shows. Nil: it failed (and that is reported), was asked for
    /// already, or something else was asked for or chosen meanwhile.
    @discardableResult
    public func newNote(from templateId: String, fromBanner: Bool = false) async -> String? {
        // The banner's button is on a note's page, not on a list: a Personal note doesn't leave
        // Personal for whichever list is open. The core finds it the template's notebook.
        let home = library.allNotes.first { $0.meta.id == templateId }?.meta.notebookId
        let stays = fromBanner && isPersonal(home) && !isPersonal(selectedNotebook)
        let book = stays ? nil : selectedNotebook
        return await make(templateId) {
            await self.library.drain()   // the words just typed in the template are in the new note
            return await self.library.newNote(from: templateId, in: book)
        }
    }

    /// Today's note's id, as `newNote(from:)`.
    @discardableResult
    public func openTodaysNote() async -> String? {
        let book = selectedNotebook
        return await make("today") { await self.library.todaysNote(in: book) }
    }

    /// Two quick taps on an entry make one note, and the last entry tapped is the one shown,
    /// unless another note was chosen meanwhile.
    func make(_ key: String, _ op: () async -> String?, show: ((String) async -> Void)? = nil) async -> String? {
        wanted = key
        guard making.insert(key).inserted else { return nil }
        defer { making.remove(key) }
        let before = picks
        guard let id = await op() else { return nil }
        // Picking the new note itself (a window with nothing selected does) is no other choice.
        guard wanted == key, picks == before || picked == id else {
            // Or its title would take the keyboard whenever it is chosen later.
            if picked != id { library.dropCaret(id) }
            return nil
        }
        if let show { await show(id) } else { await self.show(id) }
        return id
    }

    /// Makes the selected note a template, or stops using it as one.
    public func setTemplate(_ on: Bool, for id: String? = nil) async {
        await update(id) { try $0.setTemplate(id: $1, on: on) }
        await library.refresh()
    }

    // MARK: Saving

    /// Queues `op` after everything already queued in this window.
    @discardableResult
    private func enqueue(_ op: @escaping @MainActor () async -> Void) -> Task<Void, Never> {
        let previous = queue
        let task = Task { @MainActor in
            await previous?.value
            await op()
        }
        queue = task
        return task
    }

    /// The editor's whole text after a change to note `id`. Queues the save synchronously, so a
    /// keystroke is never behind a note switch or a quit.
    public func type(text: String, in id: String) {
        lastTyped = .now
        library.recorder.typed(id, from: typed[id] ?? sent[id] ?? "", to: text)
        typed[id] = text
        enqueue { await self.send(id: id, text: text) }
    }

    /// `type`, then waits for the save. `noteId` defaults to the selected note.
    public func edit(text: String, in noteId: String? = nil) async {
        guard let id = noteId ?? selectedNoteId else { return }
        type(text: text, in: id)
        await flush()
    }

    /// What an editor built now should show for note `id`: the newest text typed here (even if
    /// its save is still queued), else the open note's body.
    public func latestText(for id: String) -> String? {
        typed[id] ?? (openNote?.meta.id == id ? openNote?.body : nil)
    }

    /// Waits until everything queued in this window is saved.
    public func flush() async { await queue?.value }

    private func send(id: String, text: String) async {
        var from = sent[id], base = versions[id]
        do {
            // Not read here, or dropped by a lock: the edit is against what the note holds now.
            if from == nil {
                let n = try await library.run { try $0.note(id: id) }
                (from, base) = (n.body, n.version)
            }
            let edits = smallEdits(from: from ?? "", to: text)
            if edits.isEmpty { sent[id] = text; return }
            let base = base
            let v = try await library.run { try $0.applyEdit(id: id, edits: edits, baseVersion: base) }
            versions[id] = v
            sent[id] = text
            failedSaves.remove(id)
            deleted[id] = nil
            // Keep the open note current: a view built again from it (the phone reopening it) shows what was saved.
            if openNote?.meta.id == id { openNote?.body = text; openNote?.version = v }
            library.noteEdited(id, by: self)
            if id == selectedNoteId {
                scheduleListRefresh()
                // Typing can rewrite an agent's lines: their tint and Undo change.
                if agentReview != nil { await loadReview(id) }
            }
        } catch {
            // Not saved: the editor still has the text, and the next save sends it again.
            notSaved(id, error)
            stale.insert(id)
            library.keepUnsavedError()
            return
        }
        if stale.contains(id) { Task { await self.offerReload(id) } }
    }

    /// Said once, not at every key; a lock holding it up is said by `saveError`.
    private func notSaved(_ id: String, _ error: Error) {
        // In the words `saveError` has at quit. The lists can still have the note: they are older,
        // or its file can't be removed here yet.
        let copyIt = isDeleted(error) && unsaved(id)
        if copyIt, deleted[id] == nil { deleted[id] = isLocked(id) }
        if failedSaves.insert(id).inserted, !isAway(id) { library.report(error, saying: copyIt ? deletedElsewhere : nil) }
    }

    private func scheduleListRefresh() {
        listRefresh?.cancel()
        listRefresh = Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(400))
            if !Task.isCancelled { await library.refresh() }
        }
    }

    // MARK: Locking

    private func isLocked(_ id: String) -> Bool { library.allNotes.contains { $0.meta.id == id && $0.meta.locked } }
    private func unsaved(_ id: String) -> Bool { typed[id] != nil && typed[id] != sent[id] }

    /// Locked, and no held key opens it.
    private func isAway(_ id: String) -> Bool { library.lockedAway.contains(id) }

    /// The selected note, while it is locked and no held key opens it (it opens again by itself
    /// once one does).
    public var lockedNote: NoteMeta? {
        guard let id = selectedNoteId, isAway(id) else { return nil }
        // Deleted elsewhere, it is in no list, but typing in it that isn't saved is still here.
        return library.allNotes.first { $0.meta.id == id }?.meta ?? openNote?.meta
    }

    var holdsUnsavedLockedText: Bool { typed.keys.contains { deleted[$0] == nil && isAway($0) && unsaved($0) } }
    var holdsUnsavedDeletedText: Bool { deleted.keys.contains { unsaved($0) } }
    /// Not only unsaved text: a letter typed and taken back leaves what was saved last.
    var heldDeletedLocked: [String] { deleted.filter { $0.value && (typed[$0.key] ?? sent[$0.key]) != nil }.map(\.key) }

    /// Notes that left the lists, `locked` the locked ones: those this window has text of.
    func notesGone(_ ids: Set<String>, locked: Set<String>) {
        for id in ids where sent[id] != nil || typed[id] != nil { deleted[id] = locked.contains(id) }
    }

    /// Notes no held key opens: after the saves still queued, forget their text and close
    /// their image or recording. Typing that couldn't be saved stays.
    func dropLockedText() {
        // Now, not behind the queued saves.
        if let id = selectedNoteId, isAway(id) {
            links = NoteLinks()
            lockHistory()
        }
        enqueue {
            for id in Set(self.sent.keys).union(self.typed.keys) where self.isAway(id) && !self.unsaved(id) {
                (self.sent[id], self.typed[id], self.versions[id]) = (nil, nil, nil)
            }
            if let id = self.selectedNoteId, self.isAway(id) {
                (self.agentReview, self.pendingReload, self.showingChanges, self.panel) = (nil, nil, false, nil)
                if !self.unsaved(id) { self.openNote = nil }
                // Again: until now the editor could still ask for its pictures.
                self.library.renderer.drop()
            }
            self.library.keepUnsavedError()
        }
    }

    /// Whether the text of note `id`, open here, can still be read. Its editor is there a moment longer
    /// than its key, or much longer with typing that couldn't be saved.
    public func isReadable(_ id: String) -> Bool { openNote?.meta.id == id && !isAway(id) }

    /// Quick Look, Open in Preview, drag-out and Share write or hand over plain copies: only
    /// for an open note that isn't locked.
    public var openNotePreviewAllowed: Bool {
        guard let note = openNote else { return false }
        return previewAllowed(note.meta) && !isLocked(note.meta.id)
    }

    /// Note › Lock Note. The first time it sets the lock up, and with the keys away it asks for
    /// the password (`lockSheet`); the note locks once that sheet is done.
    public func lockSelectedNote() async {
        guard let id = selectedNoteId else { return }
        let lock = library.lock
        await withKeys(lock.setUp && lock.unlocked, setUp: true) { try await self.library.lockNote(id) }
    }

    /// Note › Remove Lock: asks for the password first if the keys are away.
    public func removeLockFromSelectedNote() async {
        guard let id = selectedNoteId else { return }
        await withKeys(library.lock.setUp && !isAway(id), setUp: false) { try await self.library.removeLock(id) }
    }

    /// The set-up or password sheet closed; `done`: it worked. Runs what was waiting for it.
    public func lockSheetDone(_ done: Bool) async {
        let action = afterLockSheet
        (lockSheet, afterLockSheet) = (nil, nil)
        if done, let action { await lockAction(action) }
    }

    /// `ready`: the keys it needs are held. Else the set-up (`setUp`, the first time) or password sheet first.
    private func withKeys(_ ready: Bool, setUp: Bool, _ action: @escaping @MainActor () async throws -> Void) async {
        if ready { await lockAction(action); return }
        guard library.lock.setUp || setUp else { return }
        afterLockSheet = action
        lockSheet = library.lock.setUp ? .unlock : .setUp
    }

    private func lockAction(_ action: @MainActor () async throws -> Void) async {
        lockError = nil
        do { try await action() } catch { lockError = describe(error) }
    }

    /// Keys for notes `ids` are back: typing a lock held up is saved, and the selected one opens again.
    func keysBack(_ ids: Set<String>) async {
        enqueue {
            for (id, text) in self.typed where ids.contains(id) && self.unsaved(id) {
                await self.send(id: id, text: text)
            }
        }
        if let id = selectedNoteId, ids.contains(id), openNote == nil { await selectNote(id) }
    }

    // MARK: Backlinks

    /// Asks the core again who links to the open note. One load runs at a time, with at most
    /// one more waiting: mentions can hold the vault for seconds.
    @discardableResult
    func reloadLinks() -> Task<Void, Never> {
        if let linksWaiting { return linksWaiting }
        let previous = linksTask
        let task = Task { @MainActor in
            await previous?.value
            while ContinuousClock.now < linksDue { try? await Task.sleep(until: linksDue, clock: .continuous) }
            linksWaiting = nil
            await loadLinks()
        }
        (linksTask, linksWaiting) = (task, task)
        return task
    }

    /// Every note's details, less what typing in note `id` changes: that can't move its links.
    private func stamp(_ id: String) -> [String: NoteMeta] {
        Dictionary(library.allNotes.map { n in
            var m = n.meta
            if m.id == id { m.updatedAt = 0 }
            return (m.id, m)
        }, uniquingKeysWith: { a, _ in a })
    }

    private func loadLinks() async {
        // Nothing beside "This note is locked".
        guard let id = selectedNoteId, openNote?.meta.id == id, !isAway(id) else { links = NoteLinks(); return }
        linksStamp = stamp(id)
        linkLoads += 1
        do {
            // Two questions: "Linked from" doesn't wait for the mentions scan.
            let linked = try await library.run { try $0.backlinks(id: id) }
            // Another note, or a lock, since the question.
            guard id == selectedNoteId, !isAway(id) else { return }
            links = withoutLocked(NoteLinks(linked: linked, mentions: links.mentions))
            let mentions = try await library.run { try $0.unlinkedMentions(id: id) }
            guard id == selectedNoteId, !isAway(id) else { return }
            links = withoutLocked(NoteLinks(linked: links.linked, mentions: mentions))
        } catch {
            // What is shown stays, and the next refresh asks again.
            if id == selectedNoteId { linksStamp = nil }
        }
    }

    private func withoutLocked(_ l: NoteLinks) -> NoteLinks {
        let locked = Set(library.allNotes.filter { $0.meta.locked }.map(\.meta.id))
        return NoteLinks(linked: l.linked.filter { !locked.contains($0.id) },
                         mentions: l.mentions.filter { !locked.contains($0.id) && !linking.contains($0.id) })
    }

    /// Makes the first plain mention of the open note in note `src` a link.
    public func link(mentionIn src: String) async {
        // The row goes at once: a second press would link the next mention too.
        guard let target = selectedNoteId, let row = links.mentions.firstIndex(where: { $0.id == src }) else { return }
        links.mentions.remove(at: row)
        linking.insert(src)   // and a load under way doesn't bring it back
        await library.drain()   // typing in `src` in any window comes first
        do { _ = try await library.run { try $0.linkMention(src: src, target: target) } } catch { library.report(error) }
        linking.remove(src)
        // No change event comes for this: tell the windows showing `src`.
        library.noteEdited(src, by: self)
        await offerReload(src)
        linksStamp = nil   // also when there was nothing to link: the list was out of date
        await library.refresh()
        await linksTask?.value
    }

    // MARK: Version History

    public func showHistory() {
        guard let id = selectedNoteId, openNote?.meta.id == id, !isAway(id) else { return }
        guard history?.noteId != id else { return }   // open already: keep the chosen version
        closeHistory()
        historyAt = editedAt(id)
        let model = HistoryModel(noteId: id, library: library) { [weak self] in await self?.flush() }
        history = model
        Task { await model.load() }
    }

    public func closeHistory() {
        if let history { closedHistory = history }
        history?.stop()   // its sheet still shows it while closing
        history = nil
    }

    /// Notes deleted for good elsewhere: after the saves still queued, nothing of them stays.
    /// Typing that can't be saved stays in the editor, as through a lock.
    private func dropGone(_ ids: Set<String>) {
        enqueue {
            for id in ids {
                // The two lists are read one after the other: a note can fall between them.
                do {
                    _ = try await self.library.run { try $0.note(id: id) }
                    self.deleted[id] = nil
                    continue
                } catch WaymarkError.NotFound {} catch { continue }
                self.endQuestion(id)
                self.renamedFrom[id] = nil
                if self.selectedNoteId == id {
                    self.links = NoteLinks()
                    self.lockHistory()
                }
                guard !self.unsaved(id) else { continue }
                (self.sent[id], self.typed[id], self.versions[id]) = (nil, nil, nil)
                guard self.selectedNoteId == id else { continue }
                (self.openNote, self.agentReview, self.pendingReload, self.showingChanges, self.panel) = (nil, nil, nil, false, nil)
                // Again, as at a lock: until now the editor could still ask for its pictures.
                if self.deleted[id] == true { self.library.renderer.drop() }
            }
            self.library.keepUnsavedError()
        }
    }

    /// The note locked or is gone: what was loaded goes too.
    private func lockHistory() {
        closedHistory?.drop()   // a sheet can still hold it
        history?.drop()
        history = nil
    }

    private func editedAt(_ id: String) -> Int64? { library.allNotes.first { $0.meta.id == id }?.meta.updatedAt }

    /// Brings back the open note's text at `version`, after the typing still queued, which
    /// stays in the history. The editor gets it as one undoable reload.
    public func restoreVersion(_ version: String) async {
        guard let id = selectedNoteId else { return }
        await update(id) {
            let meta = try $0.restoreVersion(id: $1, version: version)
            // The agent's lines can be gone: nothing is left to review.
            return meta.agent ? try $0.keepAgentEdits(id: $1) : meta
        }
        closeHistory()
        library.noteEdited(id, by: self)
        await offerReload(id)
        await library.refresh()
    }

    /// The library's lists are new. `justLocked`: notes locked since the last ones. `gone`:
    /// notes that were in the last ones and are deleted now.
    func libraryRefreshed(justLocked: Set<String>, gone: Set<String> = []) {
        // At once: a load can take seconds.
        links = withoutLocked(links)
        // Deleted here, in another window or by sync: its list is no more.
        if let book = selectedNotebook, findNotebook(book, in: library.notebooks) == nil { selection = .allNotes }
        if !gone.isEmpty { dropGone(gone) }
        guard let id = selectedNoteId, !gone.contains(id) else { return }
        if justLocked.contains(id) || isAway(id) { lockHistory() }
        if isAway(id) { links = NoteLinks() }
        if linksStamp != stamp(id) { reloadLinks() }
        // Only for its own note's changes: each load restarts the lock's idle time.
        if let history, historyAt != editedAt(id) {
            historyAt = editedAt(id)
            Task { await history.load() }
        }
    }

    /// An agent or sync changed note `id` (nil: any). The stamp can miss a change that didn't
    /// move a note's edit time.
    func changedOutside(_ id: String?) {
        if id == nil || id != selectedNoteId { linksStamp = nil }
        if id == nil || id == selectedNoteId { historyAt = nil }
    }

    // MARK: Links to a renamed note

    /// The title field of note `id` was left: asks about the links to the title it had, or
    /// changes them at once, as the vault is set.
    @discardableResult
    public func titleDone(_ id: String) -> Task<Void, Never> {
        let left = renamedFrom[id]?.change
        return afterRenames {
            guard self.renamedFrom[id] != nil else { return }
            await self.library.drain()
            // Typed on since: that rename isn't over, and ends when the title is left again.
            guard let from = self.renamedFrom[id], from.change == left else { return }
            do {
                let found = try await self.library.run { try $0.renamed(id: id, oldTitle: from.title) }
                if let found, found.ask > 0 { await self.library.refresh() }   // the question can name the new title
                // No link can hold this title: the old one counts for the next.
                guard let found else { self.endQuestion(id); return }
                let edits = found.edits.filter { !$0.undo.isEmpty }
                if !edits.isEmpty {
                    self.showDone(RenameBar(noteId: id, oldTitle: from.title, phase: .done(edits)))
                    await self.linksChanged(edits, of: id, change: from.change)
                } else if found.ask > 0 {
                    // Not Now or typed on meanwhile; and an update asked for meanwhile comes next.
                    guard self.renamedFrom[id]?.change == from.change, !self.isUpdating(id) else { return }
                    self.show(RenameBar(noteId: id, oldTitle: from.title, phase: .ask(notes: Int(found.ask))))
                } else {
                    self.endQuestion(id)
                    self.forgetTitle(id, unlessTypedSince: from.change)
                }
            } catch {
                if isDeleted(error) {
                    self.endQuestion(id)
                    self.renamedFrom[id] = nil
                } else if !self.failedSaves.contains(id) {   // else said already
                    self.library.report(error)
                }
            }
        }
    }

    /// The window closes or the app quits, maybe with the cursor still in the title. Only with
    /// Always update does the rename end there: nobody would see a question.
    public func finishRename() async {
        if library.onRename == .always, let id = selectedNoteId { titleDone(id) }   // not `openNote`: Lock Now takes that away
        await renames?.value
    }

    /// Update Links: every link to the title in the question gets the one the note has now.
    /// `pressed`: the bar whose button it was. By the time this runs another one can show.
    public func updateLinks(_ pressed: RenameBar? = nil) async {
        guard let bar = renameBar, bar.noteId == (pressed ?? shownBar)?.noteId, case .ask(let notes) = bar.phase else { return }
        let id = bar.noteId, old = bar.oldTitle
        renameBar?.phase = .updating(notes: notes)
        await afterRenames {
            let change = self.renamedFrom[id]?.change
            await self.library.drain()   // typing in the linking notes comes first, in every window
            do {
                let (edits, wait) = try await self.library.run {
                    let edits = try $0.renameLinks(id: id, oldTitle: old).filter { !$0.undo.isEmpty }
                    // None: nothing links there now, no link can hold this title yet, or what
                    // does can't be read.
                    let found = try edits.isEmpty ? $0.renamed(id: id, oldTitle: old) : nil
                    if let found, found.ask > 0 { throw WaymarkError.Invalid(message: "The notes that link to it can't be changed.") }
                    return (edits, found == nil)
                }
                if !edits.isEmpty {
                    if self.isUpdating(id) { self.showDone(RenameBar(noteId: id, oldTitle: old, phase: .done(edits))) }
                    await self.linksChanged(edits, of: id, change: change)
                } else {
                    if self.isUpdating(id) { self.renameBar = nil }
                    if !wait { self.forgetTitle(id, unlessTypedSince: change) }
                }
            } catch {
                self.library.report(error)
                if self.isUpdating(id) { self.renameBar = isDeleted(error) ? nil : bar }
            }
        }.value
    }

    /// Puts the links back as they were spelled, and keeps what was typed since.
    public func undoLinks(_ pressed: RenameBar? = nil) async {
        // Not `renameBar`: its time can have run out during the press.
        guard let bar = pressed ?? shownBar, case .done(let edits) = bar.phase else { return }
        if renameBar == bar { renameBar = nil }   // at once: a second press has nothing to undo
        await afterRenames {
            await self.library.drain()
            do {
                let ids = try await self.library.run { try $0.undoRenameLinks(edits: edits) }
                await self.replaced(ids)
            } catch {
                self.library.report(error)
                if self.renameBar == nil { self.showDone(bar) }
            }
        }.value
    }

    /// Not Now: this rename isn't asked about again.
    public func dismissRename(_ pressed: RenameBar? = nil) {
        guard let bar = renameBar, bar.noteId == (pressed ?? shownBar)?.noteId, case .ask = bar.phase else { return }
        (renameBar, renamedFrom[bar.noteId]) = (nil, nil)
    }

    /// One after another. Not in the window's own queue: they wait for that one (`drain`).
    @discardableResult
    private func afterRenames(_ op: @escaping @MainActor () async -> Void) -> Task<Void, Never> {
        let previous = renames
        let task = Task { @MainActor in
            await previous?.value
            await op()
        }
        renames = task
        return task
    }

    private func isUpdating(_ id: String) -> Bool {
        if case .updating? = renameBar?.phase { renameBar?.noteId == id } else { false }
    }

    private func show(_ bar: RenameBar) {
        // Takes the place of a question about another note, as Not Now would.
        if let last = renameBar, last.noteId != bar.noteId { renamedFrom[last.noteId] = nil }
        renameBar = bar
    }

    private func showDone(_ bar: RenameBar) {
        show(bar)
        Task { [weak self, undoShown] in
            try? await Task.sleep(for: undoShown)
            if self?.renameBar == bar { self?.renameBar = nil }
        }
    }

    /// The bar moves the note's lines when it comes and when it goes. A mouse button that is down would
    /// then select those that pass under the pointer, and the second press of a double click the word
    /// that is there by then: the next letter replaces them.
    private var isPressing: Bool {
        #if os(macOS)
        // AppKit follows the mouse in a loop of its own until the button is up.
        RunLoop.main.currentMode == .eventTracking || ProcessInfo.processInfo.systemUptime - pressEnd < NSEvent.doubleClickInterval
        #else
        false
        #endif
    }

    /// The mouse button was pressed in the note's text, and is up again.
    public func textPressed() { pressEnd = ProcessInfo.processInfo.systemUptime }

    private func showBar() {
        guard !showsLater else { return }
        guard isPressing else { shownBar = renameBar; return }
        showsLater = true
        Task {
            while isPressing { try? await Task.sleep(for: .milliseconds(20)) }
            (showsLater, shownBar) = (false, renameBar)
        }
    }

    private func endQuestion(_ id: String) {
        if let bar = renameBar, bar.noteId == id, case .ask = bar.phase { renameBar = nil }
    }

    private func forgetTitle(_ id: String, unlessTypedSince change: Int?) {
        if renamedFrom[id]?.change == change { renamedFrom[id] = nil }
    }

    private func linksChanged(_ edits: [LinkEdit], of id: String, change: Int?) async {
        // That rename is over: the next one by an agent or a sync isn't the person's. A title
        // typed on meanwhile counts from what the links say now.
        forgetTitle(id, unlessTypedSince: change)
        renamedFrom[id]?.title = edits[0].title
        await replaced(edits.map(\.id))
    }

    /// No change event comes for these: the windows showing them get the new text.
    private func replaced(_ ids: [String]) async {
        for id in ids { await library.noteReplaced(id) }
        await library.refresh()
    }

    // MARK: Changes from elsewhere (agents, sync, other windows)

    func externalChange(_ id: String?) async {
        guard let open = selectedNoteId, id == nil || id == open else { return }
        let pause = 0.3 - Date.now.timeIntervalSince(lastTyped)
        if pause > 0 {
            stale.insert(open)
            // The last keystroke may be saved already: with no save left to offer it, look again.
            Task { [weak self] in
                try? await Task.sleep(for: .seconds(pause))
                if let self, self.stale.contains(open) { await self.externalChange(open) }
            }
            return
        }
        await offerReload(open)
    }

    func offerReload(_ id: String) async {
        guard id == selectedNoteId, let from = sent[id] else { return }
        // Before the read: a change that lands during it marks the note again.
        stale.remove(id)
        guard let n = try? await library.run({ try $0.note(id: id) }) else { stale.insert(id); return }
        guard id == selectedNoteId else { return }
        openNote?.meta = n.meta
        await loadReview(id)
        // A save landed meanwhile: its text is newer than this read. No other may come to offer
        // it again, so read again now.
        guard sent[id] == from else { await offerReload(id); return }
        if n.body == from {
            versions[id] = n.version
            pendingReload = nil   // the change it offered was taken back
        } else {
            pendingReload = Reload(id: id, from: from, text: n.body, version: n.version)
        }
    }

    /// The editor showed `r.from` and now shows `r.text`. False if the offer is out of date.
    @discardableResult
    public func acceptReload(_ r: Reload) -> Bool {
        guard pendingReload == r, sent[r.id] == r.from else { declineReload(r); return false }
        pendingReload = nil
        library.recorder.changedElsewhere(r.id)
        sent[r.id] = r.text
        typed[r.id] = r.text
        versions[r.id] = r.version
        if openNote?.meta.id == r.id { openNote?.body = r.text; openNote?.version = r.version }
        return true
    }

    /// The editor had unsent typing: keep it; the reload is offered again after the next save,
    /// or now if that typing was saved since the offer.
    public func declineReload(_ r: Reload) {
        if pendingReload == r { pendingReload = nil }
        stale.insert(r.id)
        if sent[r.id] != r.from { Task { await offerReload(r.id) } }
    }

    // MARK: Agent review

    private func loadReview(_ id: String) async {
        let r = try? await library.run { try $0.agentReview(id) }
        if id == selectedNoteId { agentReview = r ?? nil }
    }

    /// Accepts the agents' changes: the marker and tints go.
    public func keepAgentEdits() async {
        guard let id = selectedNoteId else { return }
        await update(id) { try $0.keepAgentEdits(id: $1) }
        showingChanges = false
        library.noteEdited(id, by: self)   // other windows on this note drop the bar too
        await loadReview(id)
        await library.refresh()
    }

    /// Takes the agents' changes back, keeping the user's. The editor gets the result as a
    /// reload: one undoable replacement, so ⌘Z brings the agent's text back.
    public func undoAgentEdit() async {
        guard let id = selectedNoteId else { return }
        await update(id) { try $0.undoAgentEdit(id: $1) }
        showingChanges = false
        // Other windows on this note must reload too, or their next keystrokes land at offsets
        // computed against text that still has the agent's lines.
        library.noteEdited(id, by: self)
        await offerReload(id)
        await library.refresh()
    }

    // MARK: Editor support

    /// Stores an image (encrypted, like notes) and returns the Markdown that shows it.
    public func addImage(_ data: Data) async throws -> String {
        // Before it is stored: a refused file would stay behind, in a locked note sealed into it.
        let type = CGImageSourceCreateWithData(data as CFData, nil).flatMap(CGImageSourceGetType).flatMap { UTType($0 as String) }
        guard let type, [UTType.png, .jpeg, .gif, .webP].contains(type) else {
            throw WaymarkError.Invalid(message: "only PNG, JPEG, GIF and WebP images can be added")
        }
        let note = selectedNoteId
        let hash: String
        if let note {
            // For the note: a locked one's file may only be written sealed.
            hash = try await library.run { try $0.addMediaFor(noteId: note, bytes: data).hash }
        } else {
            hash = try await library.run { try $0.addImage(bytes: data) }
        }
        library.imageCache.setObject(data as NSData, forKey: hash as NSString)
        if let note { await library.mediaText.enqueue(noteId: note, hash: hash, kind: .image) }
        return "![](wm-img://\(hash))"
    }

    /// Opens the note a `[[wiki link]]` names (title, ignoring case). False if there's none.
    public func openNote(titled title: String) async -> Bool {
        let t = title.trimmingCharacters(in: .whitespaces)
        guard let n = library.allNotes.first(where: { !$0.meta.trashed && !$0.meta.template && $0.meta.title.caseInsensitiveCompare(t) == .orderedSame })
        else { return false }
        await show(n.meta.id)
        return true
    }

    // MARK: Note details

    private func update(_ id: String?, _ body: @escaping @Sendable (Session, String) throws -> NoteMeta) async {
        guard let id = id ?? selectedNoteId else { return }
        await enqueue {
            do {
                let m = try await self.library.run { try body($0, id) }
                if self.openNote?.meta.id == id { self.openNote?.meta = m }
            } catch { self.library.report(error) }
            self.scheduleListRefresh()
        }.value
    }

    /// Queues a title change for note `id` without waiting (the title field calls this as you type).
    public func queueTitle(_ t: String, for id: String) {
        // Now, not when it is saved: the open note still has the title from before this letter.
        if let old = renamedFrom[id]?.title ?? (openNote?.meta.id == id ? openNote?.meta.title : nil) {
            titleChanges += 1
            renamedFrom[id] = (old, titleChanges)
        }
        enqueue {
            do {
                let m = try await self.library.run { try $0.setTitle(id: id, title: t) }
                self.failedSaves.remove(id)
                if self.openNote?.meta.id == id { self.openNote?.meta = m }
                self.library.noteEdited(id, by: self)   // other windows on this note show the title too
            } catch {
                self.notSaved(id, error)
            }
            self.scheduleListRefresh()
        }
    }

    public func setTitle(_ t: String, for id: String? = nil) async { await update(id) { try $0.setTitle(id: $1, title: t) } }
    public func setStatus(_ s: NoteStatus?) async { await update(nil) { try $0.setStatus(id: $1, status: s) }; await library.refresh() }
    public func setTags(_ t: [String]) async { await update(nil) { try $0.setTags(id: $1, tags: t) }; await library.refresh() }
    public func setPinned(_ p: Bool, for id: String? = nil) async { await update(id) { try $0.setPinned(id: $1, pinned: p) }; await library.refresh() }
    public func move(toNotebook book: String?) async { await update(nil) { try $0.setNotebook(id: $1, notebookId: book) }; await library.refresh() }
    /// A row's menu says which note (as `restore`, `setPinned` and `setTemplate`): going by
    /// way of the selection would reach whatever was chosen meanwhile.
    public func trash(_ id: String? = nil) async {
        guard let id = id ?? selectedNoteId else { return }
        await update(id) { try $0.trashNote(id: $1) }
        await library.refresh()
        if selectedNoteId == id, picked == id { await selectNote(nil) }
    }
    public func restore(_ id: String? = nil) async { await update(id) { try $0.restoreNote(id: $1) }; await library.refresh() }
}

public enum LockSheet: String, Identifiable, Sendable {
    case setUp, unlock
    public var id: String { rawValue }
}

public enum MetaSheet: Hashable, Identifiable, Sendable {
    case reminder(String), due(String)
    public var id: Self { self }
    public var noteId: String { switch self { case .reminder(let id), .due(let id): id } }
}
