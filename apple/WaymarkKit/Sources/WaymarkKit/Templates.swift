import Foundation
#if os(macOS)
import AppKit
#endif

/// Where the editor of a note just made puts the cursor. `at` nil: the end of the text.
public struct CaretStart: Equatable, Sendable {
    public let at: Int?
    public let focus: Bool
}

extension Library {
    /// By title, ignoring case, then id.
    public var templates: [NoteSummary] {
        func title(_ n: NoteSummary) -> String { n.meta.title.isEmpty ? "Untitled" : n.meta.title }
        return allNotes.filter { $0.meta.template && !$0.meta.trashed }.sorted { a, b in
            let order = title(a).localizedCaseInsensitiveCompare(title(b))
            return order == .orderedSame ? a.meta.id < b.meta.id : order == .orderedAscending
        }
    }

    /// A daily template is set, but no template has its id.
    public var dailyTemplateMissing: Bool {
        dailyTemplate.map { id in !templates.contains { $0.meta.id == id } } ?? false
    }

    public func setDailyTemplate(_ id: String?) async { await act { try $0.setDailyTemplate(id: id) } }

    /// Opens today's note, or makes it. Nil: it failed, and that is reported.
    public func todaysNote(in notebook: String?, now: Date = .now) async -> String? {
        await drain()   // words still queued for the daily template are in the note
        let (date, time) = stamp(now)
        return await opened(textFocus: true) { try $0.dailyNote(date: date, time: time, notebookId: notebook) }
    }

    /// The title is focused first, so the cursor waits in the text.
    func newNote(from templateId: String, in notebook: String?, now: Date = .now) async -> String? {
        let (date, time) = stamp(now)
        return await opened(textFocus: false) {
            try $0.newFromTemplate(templateId: templateId, title: nil, notebookId: notebook, date: date, time: time)
        }
    }

    /// For a note that was made and not shown.
    func dropCaret(_ id: String) {
        carets[id] = nil
        titleFocus.remove(id)
    }

    /// Once, for the editor of a note just made. Nothing for one locked since.
    public func takeCaret(_ id: String) -> CaretStart? {
        let c = carets.removeValue(forKey: id)
        return lockedSince(id) ? nil : c
    }

    /// Once, for its title field.
    public func takeTitleFocus(_ id: String) -> Bool {
        titleFocus.remove(id) != nil && !lockedSince(id)
    }

    private func lockedSince(_ id: String) -> Bool { allNotes.contains { $0.meta.id == id && $0.meta.locked } }

    /// The date and time the placeholders take, in the device's zone.
    private func stamp(_ now: Date) -> (String, String) {
        let t = localTime(now, in: .current).split(separator: "T")
        return (String(t[0]), String(t[1]))
    }

    /// `textFocus` false: a made note's title is focused instead.
    private func opened(textFocus: Bool, _ body: @Sendable (Session) throws -> OpenedNote) async -> String? {
        do {
            let n = try await run(body)
            // Before the refresh: a window can select the note, and build its editor, during it.
            if n.created {
                carets[n.id] = CaretStart(at: n.cursor.map(Int.init), focus: textFocus)
                if !textFocus { titleFocus.insert(n.id) }
            }
            markStarted()
            await refresh()
            return n.id
        } catch {
            report(error)
            return nil
        }
    }
}

/// `at` in the text as it is now: in bounds, and never inside a character of several units.
public func caretLocation(_ at: Int?, in text: String) -> Int {
    let s = text as NSString
    guard let at, at < s.length else { return s.length }
    return s.rangeOfComposedCharacterSequence(at: max(0, at)).location
}

/// A template as the menus list it. `number`: its ⌥⌘ key, for the first nine.
public struct TemplateEntry: Identifiable, Equatable, Sendable {
    public let id: String
    public let title: String
    public let number: Int?
}

/// A row of the "Daily note template" picker. `id` nil: a blank note.
public struct DailyChoice: Equatable, Sendable {
    public let id: String?
    public let title: String
}

extension Library {
    public var templateEntries: [TemplateEntry] {
        templates.enumerated().map { i, n in
            TemplateEntry(id: n.meta.id, title: n.meta.title.isEmpty ? "Untitled" : n.meta.title, number: i < 9 ? i + 1 : nil)
        }
    }

    public var dailyTemplateChoices: [DailyChoice] {
        var all = [DailyChoice(id: nil, title: "Blank")] + templateEntries.map { DailyChoice(id: $0.id, title: $0.title) }
        // Still chosen, so it has a row to show.
        if dailyTemplateMissing { all.append(DailyChoice(id: dailyTemplate, title: "Blank (template missing)")) }
        return all
    }
}

extension Library {
    /// The vault is open: a menu bar command before that would be dropped.
    public var canMakeNotes: Bool { phase == .ready || phase == .firstLaunch }
}

extension Browser {
    /// What the list shows notes of: everything, while a search looks in all notebooks.
    public var listed: SidebarItem { searchAll && !query.isEmpty ? .allNotes : selection }

    /// `name`: the selection's.
    public func noMatchTitle(in name: String) -> String {
        let place = searchAll ? "notes" : selection == .templates ? "templates" : "notes in \(name)"
        return "No \(place) match “\(query)”"
    }
}

/// Under the list's title.
public func listSubtitle(_ count: Int, in item: SidebarItem) -> String {
    let noun = item == .templates ? "template" : "note"
    return "\(count) \(noun)\(count == 1 ? "" : "s")"
}

/// The confirmation for deleting a notebook; `n` from `noteCount`, templates too.
public func deleteNotebookMessage(notes n: Int) -> String {
    n == 1 ? "Its 1 note moves to Trash." : "Its \(n) notes move to Trash, including those in notebooks inside it."
}

extension SidebarItem {
    /// What an empty list says where "No notes in …" doesn't fit.
    public var emptyText: (title: String, message: String)? {
        self == .templates ? ("No templates", "Make any note a template from Note › Make Template") : nil
    }
}

#if os(macOS)
/// The title field's placeholder, which also tells its editor from another field's.
public let titlePlaceholder = "Untitled"

/// The text to save when the title's own editor changed in a way its binding doesn't hear of:
/// an undo or redo, and (`undone`) the typing after one; and a word still being composed, as
/// with Telex, which would be lost if another note is chosen before it is committed.
/// `responder`: what has the keyboard in the title's window. Nil: another view's, as a search
/// or find field sharing that editor.
@MainActor public func titleFieldText(after change: Notification, in responder: NSResponder?, undone: Bool) -> String? {
    guard let editor = responder as? NSTextView, editor.isFieldEditor,
          (editor.delegate as? NSTextField)?.placeholderString == titlePlaceholder else { return nil }
    let ours = change.name == NSText.didChangeNotification
        ? (undone || editor.hasMarkedText()) && change.object as? NSTextView === editor
        : change.object as? UndoManager === editor.undoManager
    return ours ? editor.string.replacingOccurrences(of: "\n", with: " ") : nil
}
#endif
