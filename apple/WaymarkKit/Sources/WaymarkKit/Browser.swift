import Foundation
import Observation

/// One window's view of the library: what's selected, searched and open.
@Observable @MainActor
public final class Browser {
    public let library: Library
    public var selection: SidebarItem = .allNotes
    public private(set) var query = ""
    public var searchAll = false
    public var sort: NoteSort {
        didSet { defaults.set(sort.rawValue, forKey: "sort") }
    }
    public private(set) var selectedNoteId: String?
    public private(set) var openNote: NoteWithVersion?
    /// Bumped when the open note's text changed outside this window: the editor reloads it.
    public private(set) var reloadToken = 0
    private var searchResults: [NoteSummary] = []

    @ObservationIgnored private let defaults: UserDefaults
    @ObservationIgnored private var sent: [String: String] = [:]
    @ObservationIgnored private var versions: [String: String] = [:]
    @ObservationIgnored private var stale: Set<String> = []
    @ObservationIgnored private var lastTyped = Date.distantPast
    @ObservationIgnored private var queue: Task<Void, Never>?
    @ObservationIgnored private var searchTask: Task<Void, Never>?

    public init(library: Library, defaults: UserDefaults = .standard) {
        self.library = library
        self.defaults = defaults
        sort = NoteSort(rawValue: defaults.string(forKey: "sort") ?? "") ?? .edited
        library.onExternalChange { [weak self] id in
            Task { @MainActor in await self?.externalChange(id) }
        }
    }

    public var visibleNotes: [NoteSummary] {
        let ids: Set<String> = if case .notebook(let id) = selection { descendantIds(of: id, in: library.notebooks) } else { [] }
        if query.trimmingCharacters(in: .whitespaces).isEmpty {
            return sorted(library.allNotes.filter { matches($0.meta, selection, descendants: ids) }, by: sort)
        }
        // Search results keep their ranking.
        return searchResults.filter { searchAll ? !$0.meta.trashed : matches($0.meta, selection, descendants: ids) }
    }

    public func select(_ item: SidebarItem) async {
        selection = item
    }

    public func setQuery(_ q: String) async {
        query = q
        searchTask?.cancel()
        let task = Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(150))
            guard !Task.isCancelled else { return }
            let found = (try? await library.run { try $0.search(query: q) }) ?? []
            if !Task.isCancelled { searchResults = found }
        }
        searchTask = task
        await task.value
    }

    public func selectNote(_ id: String?) async {
        await flush()
        selectedNoteId = id
        guard let id else { openNote = nil; return }
        await load(id)
    }

    /// A new note in the selected notebook (or unfiled), selected.
    public func createNote() async {
        await flush()
        let book: String? = if case .notebook(let id) = selection { id } else { nil }
        guard let m = try? await library.run({ try $0.createNote(notebookId: book) }) else { return }
        library.markStarted()
        await library.refresh()
        if !matches(m, selection, descendants: book.map { descendantIds(of: $0, in: library.notebooks) } ?? []) {
            selection = .allNotes
        }
        await selectNote(m.id)
    }

    /// The editor's whole text after a change to note `id` (default: the selected one). Pass
    /// the id the editor shows, so a keystroke racing a note switch lands in the right note.
    /// Edits are sent in order, one at a time.
    public func edit(text: String, in noteId: String? = nil) async {
        guard let id = noteId ?? selectedNoteId else { return }
        lastTyped = .now
        let previous = queue
        let task = Task { @MainActor in
            await previous?.value
            await send(id: id, text: text)
        }
        queue = task
        await task.value
    }

    /// Waits until everything typed so far is saved.
    public func flush() async { await queue?.value }

    private func send(id: String, text: String) async {
        guard let e = singleEdit(from: sent[id] ?? "", to: text) else { return }
        let base = versions[id]
        do {
            versions[id] = try await library.run { try $0.applyEdit(id: id, edits: [e], baseVersion: base) }
            sent[id] = text
            if stale.remove(id) != nil, id == selectedNoteId { await load(id); reloadToken += 1 }
            else if id == selectedNoteId { scheduleListRefresh() }
        } catch {
            await load(id)  // the editor shows what was actually saved
            reloadToken += 1
        }
    }

    @ObservationIgnored private var listRefresh: Task<Void, Never>?
    private func scheduleListRefresh() {
        listRefresh?.cancel()
        listRefresh = Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(400))
            if !Task.isCancelled { await library.refresh() }
        }
    }

    private func load(_ id: String) async {
        guard let n = try? await library.run({ try $0.note(id: id) }) else { openNote = nil; return }
        if id == selectedNoteId { openNote = n }
        sent[id] = n.body
        versions[id] = n.version
    }

    private func externalChange(_ id: String) async {
        guard id == selectedNoteId else { return }
        // Mid-typing: keep the user's text; it merges on the next save, then reloads.
        if Date.now.timeIntervalSince(lastTyped) < 0.3 { stale.insert(id); return }
        await flush()
        await load(id)
        reloadToken += 1
    }

    private func update(_ body: @escaping @Sendable (Session, String) throws -> NoteMeta) async {
        guard let id = selectedNoteId else { return }
        await flush()
        do {
            let m = try await library.run { try body($0, id) }
            openNote?.meta = m
        } catch {}
        await library.refresh()
    }

    public func setTitle(_ t: String) async { await update { try $0.setTitle(id: $1, title: t) } }
    public func setStatus(_ s: NoteStatus?) async { await update { try $0.setStatus(id: $1, status: s) } }
    public func setTags(_ t: [String]) async { await update { try $0.setTags(id: $1, tags: t) } }
    public func setPinned(_ p: Bool) async { await update { try $0.setPinned(id: $1, pinned: p) } }
    public func move(toNotebook book: String?) async { await update { try $0.setNotebook(id: $1, notebookId: book) } }
    public func trash() async {
        await update { try $0.trashNote(id: $1) }
        await selectNote(nil)
    }
    public func restore() async { await update { try $0.restoreNote(id: $1) } }
}
