import Foundation
import Testing
@testable import WaymarkKit

@Test func titleFromHeadingOrFileName() {
    #expect(importTitle(text: "intro\n# Plan  \nbody", fileName: "x.md") == "Plan")
    #expect(importTitle(text: "no heading", fileName: "meeting notes.txt") == "meeting notes")
    #expect(importTitle(text: "# Plan\r\nbody line\r\nmore", fileName: "x.md") == "Plan")
}

@MainActor @Test func filesImportIntoTheSelectedNotebook() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    let book = try await lib.run { try $0.createNotebook(name: "Work", parent: nil) }
    await lib.refresh(); await b.select(.notebook(book))
    let dir = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    let good = dir.appending(path: "plan.md"); try "# Plan\n👋".write(to: good, atomically: true, encoding: .utf8)
    let bad = dir.appending(path: "blob.txt"); try Data([0xFF, 0xFE, 0x00, 0xC3]).write(to: bad)
    let r = await b.importFiles([good, bad])
    #expect(r.ids.count == 1 && r.errors == [.notText("blob.txt")])
    let n = try await lib.run { try $0.note(id: r.ids[0]) }
    #expect(n.meta.title == "Plan" && n.body == "# Plan\n👋" && n.meta.notebookId == book)
}

@MainActor @Test func droppingANoteOnSidebarItems() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    let book = try await lib.run { try $0.createNotebook(name: "Work", parent: nil) }
    await b.createNote(); let id = b.selectedNoteId!
    #expect(await b.move(note: id, to: .notebook(book)))
    #expect(await b.move(note: id, to: .status(.active)))
    #expect(await b.move(note: id, to: .inbox))
    #expect(try await lib.run { try $0.note(id: id) }.meta.notebookId == nil)
    #expect(await b.move(note: id, to: .notebook(book)))
    #expect(await b.move(note: "not-a-note", to: .trash) == false)
    #expect(await b.move(note: id, to: .allNotes) == false)
    #expect(await b.move(note: id, to: .trash))
    let m = try await lib.run { try $0.note(id: id) }.meta
    #expect(m.notebookId == book && m.status == .active && m.trashed)
}
