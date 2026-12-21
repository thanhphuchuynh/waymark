import Foundation

public enum ImportError: Error, Equatable {
    case notText(String), tooLarge(String)   // file name

    public var message: String {
        switch self {
        case .notText(let n): "\(n) isn't a text file."
        case .tooLarge(let n): "\(n) is larger than 10 MB."
        }
    }
}

/// "# First heading" → that heading; else the file name without its extension.
public func importTitle(text: String, fileName: String) -> String {
    for line in text.split(separator: "\n", omittingEmptySubsequences: true) where line.hasPrefix("# ") {
        let t = line.dropFirst(2).trimmingCharacters(in: .whitespaces)
        if !t.isEmpty { return t }
    }
    return (fileName as NSString).deletingPathExtension
}

extension Browser {
    /// New notes from .md / .txt files, in the selected notebook (Inbox otherwise).
    public func importFiles(_ urls: [URL]) async -> (ids: [String], errors: [ImportError]) {
        var ids: [String] = [], errors: [ImportError] = []
        let book: String? = if case .notebook(let b) = selection { b } else { nil }
        for url in urls {
            let name = url.lastPathComponent
            let size = (try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
            guard size <= 10_000_000 else { errors.append(.tooLarge(name)); continue }
            guard let data = try? Data(contentsOf: url), let text = String(data: data, encoding: .utf8) else {
                errors.append(.notText(name)); continue
            }
            let title = importTitle(text: text, fileName: name)
            do {
                ids.append(try await library.run { s in
                    let id = try s.createNote(notebookId: book).id
                    _ = try s.setTitle(id: id, title: title)
                    if !text.isEmpty { _ = try s.applyEdit(id: id, edits: [TextEdit(from: 0, to: 0, insert: text)], baseVersion: nil) }
                    return id
                })
            } catch { library.report(error) }
        }
        if !ids.isEmpty { library.markStarted(); await library.refresh() }
        return (ids, errors)
    }

    /// A note dropped on a sidebar item: a notebook (or Inbox = none) moves it, a status sets it,
    /// Trash trashes it. Unknown notes and other targets do nothing.
    @discardableResult
    public func move(note id: String, to target: SidebarItem) async -> Bool {
        guard library.allNotes.contains(where: { $0.meta.id == id }) else { return false }
        let change: (@Sendable (Session) throws -> NoteMeta)
        switch target {
        case .notebook(let b): change = { try $0.setNotebook(id: id, notebookId: b) }
        case .inbox: change = { try $0.setNotebook(id: id, notebookId: nil) }
        case .status(let s): change = { try $0.setStatus(id: id, status: s) }
        case .trash: change = { try $0.trashNote(id: id) }
        default: return false
        }
        do { _ = try await library.run(change) } catch { library.report(error); return false }
        if target == .trash, selectedNoteId == id { await selectNote(nil) }
        await library.refresh()
        return true
    }
}
