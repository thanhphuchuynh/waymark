import Foundation
import Testing
@testable import WaymarkKit

/// Plays the editor: takes a proposed reload only if it still shows the text it was based on.
@MainActor
func settle(_ b: Browser, _ editor: inout String) async throws {
    for _ in 0..<50 where b.pendingReload == nil { try await Task.sleep(for: .milliseconds(20)) }
    guard let r = b.pendingReload else { return }
    if editor == r.from, b.acceptReload(r) { editor = r.text } else { b.declineReload(r) }
}

@MainActor @Test func agentEditWhileTypingKeepsBoth() async throws {
    let lib = await openLibrary()
    let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    var editor = "hello\nx"
    await b.edit(text: editor)
    // An agent writes while the user is mid-word.
    _ = try await lib.run { try $0.applyEdit(id: id, edits: [TextEdit(from: 0, to: 0, insert: "AGENT ")], baseVersion: nil) }
    lib.listener.noteChanged(id: id, source: .agent)
    try await Task.sleep(for: .milliseconds(50))
    editor += "y"
    await b.edit(text: editor)
    // A keystroke lands before the editor takes the reload: it must decline, not clobber.
    editor += "Q"
    try await settle(b, &editor)
    #expect(editor == "hello\nxyQ")
    await b.edit(text: editor)
    try await settle(b, &editor)
    #expect(editor == "AGENT hello\nxyQ")
    editor += "z"
    await b.edit(text: editor)
    #expect(try await body(lib, id) == "AGENT hello\nxyQz")
}

@MainActor @Test func titleGoesToTheNoteItWasTypedFor() async throws {
    let lib = await openLibrary()
    let b = Browser(library: lib)
    await b.createNote()
    let a = try #require(b.selectedNoteId)
    await b.createNote()
    await b.setTitle("for A", for: a)
    #expect(try await lib.run { try $0.note(id: a).meta.title } == "for A")
    #expect(b.openNote?.meta.title != "for A")
}

@MainActor @Test func anotherWindowSeesEdits() async throws {
    let lib = await openLibrary()
    let one = Browser(library: lib), two = Browser(library: lib)
    await one.createNote()
    let id = try #require(one.selectedNoteId)
    await two.selectNote(id)
    var shown = ""
    await one.edit(text: "typed in window one")
    try await settle(two, &shown)
    #expect(shown == "typed in window one")
}

@MainActor @Test func syncChangeReloadsTheOpenNote() async throws {
    let lib = await openLibrary()
    let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    _ = try await lib.run { try $0.applyEdit(id: id, edits: [TextEdit(from: 0, to: 0, insert: "from my other Mac")], baseVersion: nil) }
    lib.listener.notesChanged()
    var shown = ""
    try await settle(b, &shown)
    #expect(shown == "from my other Mac")
}

@MainActor @Test func quittingSavesQueuedTyping() async throws {
    let lib = await openLibrary()
    let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    b.type(text: "one", in: id)
    b.type(text: "one two", in: id)
    b.queueTitle("Last word", for: id)
    await lib.drain()
    #expect(try await body(lib, id) == "one two")
    #expect(try await lib.run { try $0.note(id: id).meta.title } == "Last word")
}

@MainActor @Test func notebookSearchIsNotCutOffByOtherMatches() async throws {
    let lib = await openLibrary()
    let b = Browser(library: lib)
    await lib.createNotebook(name: "Work", parent: nil)
    let work = try #require(lib.notebooks.first?.id)
    _ = try await lib.run { s in
        let n = try s.createNote(notebookId: work)
        _ = try s.setTitle(id: n.id, title: "plan")
        _ = try s.applyEdit(id: n.id, edits: [TextEdit(from: 0, to: 0, insert: "a long note that mentions sync once among many other words " + String(repeating: "filler ", count: 200))], baseVersion: nil)
        for i in 0..<250 {
            let m = try s.createNote(notebookId: nil)
            _ = try s.setTitle(id: m.id, title: "sync \(i)")
            _ = try s.applyEdit(id: m.id, edits: [TextEdit(from: 0, to: 0, insert: "sync sync sync")], baseVersion: nil)
        }
    }
    await lib.refresh()
    await b.select(.notebook(work))
    await b.setQuery("sync")
    #expect(b.visibleNotes.map(\.meta.title) == ["plan"])
}
