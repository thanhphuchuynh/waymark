import Foundation

public enum SidebarItem: Hashable, Sendable {
    case allNotes, inbox, agents, reminders, notebook(String), status(NoteStatus), tag(String), templates, trash
}

public func findNotebook(_ id: String, in books: [Notebook]) -> Notebook? {
    for b in books { if b.id == id { return b }; if let f = findNotebook(id, in: b.children) { return f } }
    return nil
}

/// `id` and every notebook nested under it.
public func descendantIds(of id: String, in books: [Notebook]) -> Set<String> {
    func all(_ b: Notebook) -> [String] { [b.id] + b.children.flatMap(all) }
    return Set(findNotebook(id, in: books).map(all) ?? [id])
}

public func matches(_ m: NoteMeta, _ item: SidebarItem, descendants: Set<String>) -> Bool {
    if case .trash = item { return m.trashed }
    if m.trashed { return false }
    // A template is in its own list and in no other.
    if m.template || item == .templates { return m.template && item == .templates }
    switch item {
    case .allNotes: return true
    case .inbox: return m.notebookId == nil
    case .agents: return m.agent
    case .reminders: return m.reminder != nil   // the list itself goes by `Library.reminderGroups`
    case .notebook: return m.notebookId.map(descendants.contains) ?? false
    case .status(let s): return m.status == s
    case .tag(let t): return m.tags.contains(t)
    case .templates, .trash: return true
    }
}

public enum NoteSort: String, CaseIterable, Sendable { case edited, created, title, due }

public func sorted(_ notes: [NoteSummary], by sort: NoteSort) -> [NoteSummary] {
    notes.sorted { a, b in
        if a.meta.pinned != b.meta.pinned { return a.meta.pinned }
        switch sort {
        case .edited: return a.meta.updatedAt > b.meta.updatedAt
        case .created: return a.meta.createdAt > b.meta.createdAt
        case .title: return a.meta.title.localizedCaseInsensitiveCompare(b.meta.title) == .orderedAscending
        case .due:
            // `YYYY-MM-DD` sorts as text; no due date last, ties by edited time.
            if a.meta.due != b.meta.due { return (a.meta.due ?? "~") < (b.meta.due ?? "~") }
            return a.meta.updatedAt > b.meta.updatedAt
        }
    }
}

/// Untrashed notes in notebook `id` and its children, templates too: they are deleted with it.
public func noteCount(in id: String, books: [Notebook], notes: [NoteSummary]) -> Int {
    let ids = descendantIds(of: id, in: books)
    return notes.filter { !$0.meta.trashed && $0.meta.notebookId.map(ids.contains) == true }.count
}

/// The Personal section: each personal notebook that isn't inside another one.
public func personalNotebooks(_ books: [Notebook]) -> [Notebook] {
    books.flatMap { $0.personal ? [$0] : personalNotebooks($0.children) }
}

/// The Notebooks section: the tree without the Personal ones.
public func workNotebooks(_ books: [Notebook]) -> [Notebook] {
    books.filter { !$0.personal }.map { b in
        var b = b
        b.children = workNotebooks(b.children)
        return b
    }
}
