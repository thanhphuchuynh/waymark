import Foundation

/// Under the title after a rename: the question about the links to the old title, then what
/// Update Links did.
public struct RenameBar: Equatable, Sendable {
    public enum Phase: Equatable, Sendable { case ask(notes: Int), updating(notes: Int), done([LinkEdit]) }
    public let noteId: String, oldTitle: String
    public var phase: Phase
}

/// `open`: the open note's id. The question names the new title too when that is another note.
public func renameLine(_ bar: RenameBar, open: String?, newTitle: String, lockedNotes: Bool) -> String {
    switch bar.phase {
    case .ask(let n), .updating(let n):
        let now = open == bar.noteId || newTitle.isEmpty ? "" : ", now “\(newTitle)”"
        return "\(n) \(n == 1 ? "note links" : "notes link") to “\(bar.oldTitle)”\(now)."
            + (lockedNotes ? " Locked notes aren't checked." : "")
    case .done(let edits):
        let n = edits.reduce(0) { $0 + $1.undo.count }
        return "Updated \(n) \(n == 1 ? "link" : "links")"
    }
}

extension Browser {
    /// What the bar says; nil without one.
    var renameText: String? {
        guard let bar = shownBar else { return nil }
        let notes = library.allNotes
        return renameLine(bar, open: openNote?.meta.id,
                          newTitle: notes.first { $0.meta.id == bar.noteId }?.meta.title ?? "",
                          lockedNotes: notes.contains { $0.meta.locked && !$0.meta.trashed })
    }
}

extension Library {
    public func setOnRename(_ on: OnRename) async { await act { try $0.setOnRename(on: on) } }
}
