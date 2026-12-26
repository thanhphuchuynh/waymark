import Foundation
import Testing
@testable import WaymarkKit

#if os(macOS)  // The iPhone has no import.
@MainActor @Test func filesImportIntoTheSelectedNotebook() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    let book = try await lib.run { try $0.createNotebook(name: "Work", parent: nil) }
    await lib.refresh(); await b.select(.notebook(book))
    let dir = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    let good = dir.appending(path: "plan.md"); try "# Plan\n👋".write(to: good, atomically: true, encoding: .utf8)
    let bad = dir.appending(path: "blob.txt"); try Data([0xFF, 0xFE, 0x00, 0xC3]).write(to: bad)
    let r = await b.importFiles([good, bad])
    #expect(r.ids.count == 1 && r.issues.map(\.noteTitle) == ["blob.txt"])
    let n = try await lib.run { try $0.note(id: r.ids[0]) }
    #expect(n.meta.title == "Plan" && n.body == "# Plan\n👋" && n.meta.notebookId == book)
}

@MainActor @Test func looseFilesGoThroughTheCore() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    let dir = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    let plan = dir.appending(path: "plan.md"), large = dir.appending(path: "large.txt")
    try "---\ntitle: The plan\ntags: [work]\n---\n![](a.heic) ![](gone.png)".write(to: plan, atomically: true, encoding: .utf8)
    try writeHEIC(dir.appending(path: "a.heic"), width: 40, height: 24)
    try Data(repeating: 0x61, count: 10 * 1024 * 1024 + 1).write(to: large)
    try FileManager.default.setAttributes([.modificationDate: Date(timeIntervalSince1970: 1_000_000_000)], ofItemAtPath: plan.path)
    let r = await b.importFiles([large, plan])
    let n = try await lib.run { [id = try #require(r.ids.first)] in try $0.note(id: id) }
    try #require(r.issues.map(\.noteTitle) == ["large.txt", "The plan"] && r.issues.map(\.noteId) == [nil, n.meta.id])
    #expect(r.issues[0].message.contains("10 MB") && r.issues[1].message.contains("gone.png"))
    #expect(r.ids.count == 1 && n.meta.title == "The plan" && n.meta.tags == ["work"] && n.meta.notebookId == nil)
    let hash = try #require(n.body.firstMatch(of: /^!\[\]\(wm-img:\/\/([0-9a-f]{64})\)/)).1
    #expect(try #require(await lib.image(String(hash))).starts(with: [0xFF, 0xD8, 0xFF]))
    // A new note, as before: at the top of the list however old the file is.
    #expect(n.meta.createdAt > 1_700_000_000_000 && n.meta.updatedAt > 1_700_000_000_000)
    #expect(lib.phase == .ready)
}

/// "Import again" would bring the first ones twice: loose files aren't recognised.
@MainActor @Test func stoppedLooseFilesSayWhatIsMissing() async throws {
    let vault = tempVault(), lib = await openLibrary(vault); let b = Browser(library: lib)
    let dir = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    let files = ["blob.txt", "a.md", "b.md", "c.md"].map { dir.appending(path: $0) }
    for f in files { try (f == files[2] ? "![](x.heic)" : "Text").write(to: f, atomically: true, encoding: .utf8) }
    try Data([0xFF, 0xFE, 0x00, 0xC3]).write(to: files[0])
    try writeHEIC(dir.appending(path: "x.heic"), width: 40, height: 24)
    // The disk refuses pictures.
    let images = vault.appending(path: "images")
    try FileManager.default.createDirectory(at: images, withIntermediateDirectories: true)
    try FileManager.default.setAttributes([.posixPermissions: 0o500], ofItemAtPath: images.path)
    defer { try? FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: images.path) }
    let part = await b.importFiles(files)
    #expect(part.ids.count == 1 && lib.count(.allNotes) == 1)
    #expect(part.issues.map(\.noteTitle) == ["Import stopped", "blob.txt"])
    #expect(part.issues.first?.message.hasSuffix(". The rest of these files weren't imported.") == true)
}

/// Quitting: no alert, which would hold it up; the log tells instead.
@MainActor @Test func quittingEndsLooseFilesAndWritesTheirLog() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    let dir = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    let files = (1...200).map { dir.appending(path: "\($0).md") }
    for f in files { try "![](gone.png)".write(to: f, atomically: true, encoding: .utf8) }
    let run = Task { await b.importFiles(files) }
    try await soon { !lib.stopImport.isEmpty }
    await lib.stopImports()
    let log = try #require(lib.allNotes.first { $0.meta.title.hasPrefix("Import log ") })
    #expect(try await body(lib, log.meta.id).contains("- Cancelled: The rest of these files weren't imported."))
    let r = await run.value
    #expect(r.issues.isEmpty && r.ids.count < 200)
}
#endif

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
