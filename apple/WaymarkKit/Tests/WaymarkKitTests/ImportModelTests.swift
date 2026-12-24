#if os(macOS)
import Combine
import Foundation
import ImageIO
import SQLite3
import Testing
import UniformTypeIdentifiers
@testable import WaymarkKit

private func tempDir() throws -> URL {
    let dir = FileManager.default.temporaryDirectory.appending(path: "waymark-test-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    return dir
}

private func writeHEIC(_ url: URL, width: Int, height: Int) throws {
    try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
    let ctx = try #require(CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
                                     space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue))
    ctx.setFillColor(red: 1, green: 0, blue: 0, alpha: 1)
    ctx.fill(CGRect(x: 0, y: 0, width: width, height: height))
    let dest = try #require(CGImageDestinationCreateWithURL(url as CFURL, UTType.heic.identifier as CFString, 1, nil))
    CGImageDestinationAddImage(dest, try #require(ctx.makeImage()), nil)
    #expect(CGImageDestinationFinalize(dest))
}

/// A temp Notes container: the committed synthetic store (written by `write_swift_fixture` in
/// crates/ffi/tests/import.rs) plus its photo, a HEIC.
private func container() throws -> URL {
    let dir = try tempDir()
    let fixture = URL(filePath: #filePath).deletingLastPathComponent().appending(path: "Fixtures/NoteStore.sqlite")
    try FileManager.default.copyItem(at: fixture, to: dir.appending(path: "NoteStore.sqlite"))
    try writeHEIC(dir.appending(path: "Accounts/ACCOUNT-iCloud/Media/MEDIA-4/1_0/photo.heic"), width: 32, height: 16)
    return dir
}

@MainActor private func preview(_ model: ImportModel) throws -> ImportPreview {
    guard case .preview(let p) = model.step else { throw WaymarkError.Invalid(message: "step: \(model.step)") }
    return p
}

@MainActor private func done(_ model: ImportModel) throws -> (created: Int, issues: [ImportIssue]) {
    guard case .done(let created, let issues) = model.step else { throw WaymarkError.Invalid(message: "step: \(model.step)") }
    return (created, issues)
}

/// Notes outside the Trash, not counting the import logs.
@MainActor private func imported(_ lib: Library) -> Int {
    lib.count(.allNotes) - lib.allNotes.filter { $0.meta.title.hasPrefix("Import log ") }.count
}

@Test func heicIsConvertedToJPEG() throws {
    let url = try tempDir().appending(path: "a.heic")
    try writeHEIC(url, width: 40, height: 24)
    let jpeg = try #require(jpegIfNeeded(url.path))
    #expect(jpeg.starts(with: [0xFF, 0xD8, 0xFF]))
    let src = try #require(CGImageSourceCreateWithData(jpeg as CFData, nil))
    let image = try #require(CGImageSourceCreateImageAtIndex(src, 0, nil))
    #expect(image.width == 40 && image.height == 24)
    // Anything else is left for the core to read.
    let text = try tempDir().appending(path: "a.txt")
    try "hi".write(to: text, atomically: true, encoding: .utf8)
    #expect(jpegIfNeeded(text.path) == nil)
    // Pasted bytes go the same way.
    #expect(jpegIfNeeded(try Data(contentsOf: url))?.starts(with: [0xFF, 0xD8, 0xFF]) == true)
    #expect(jpegIfNeeded(Data("hi".utf8)) == nil)
}

@MainActor @Test func connectMissingContainerShowsConnectError() async throws {
    let model = ImportModel(library: await openLibrary(), container: try tempDir().appending(path: "nothing"))
    await model.connectAppleNotes()
    #expect(model.step == .connect)
    #expect(model.error != nil)
}

@MainActor @Test func permissionDeniedGoesToPermissionStep() async throws {
    let dir = try container()
    try FileManager.default.setAttributes([.posixPermissions: 0], ofItemAtPath: dir.path)
    defer { try? FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: dir.path) }
    let model = ImportModel(library: await openLibrary(), container: dir)
    await model.connectAppleNotes()
    #expect(model.step == .permissionNeeded)
}

@MainActor @Test func fallbackHiddenBelowMacOS26() async throws {
    let lib = await openLibrary(), dir = try tempDir()
    #expect(!ImportModel(library: lib, container: dir, osMajor: 15).offersMarkdownExport)
    #expect(ImportModel(library: lib, container: dir, osMajor: 26).offersMarkdownExport)
    #expect(ImportModel(library: lib, container: dir, osMajor: 27).offersMarkdownExport)
}

@MainActor @Test func doneListsIssuesWithNoteIds() async throws {
    let lib = await openLibrary(), dir = try container()
    try FileManager.default.removeItem(at: dir.appending(path: "Accounts"))  // the photo is gone
    let model = ImportModel(library: lib, container: dir)
    await model.connectAppleNotes()
    await model.run(options: ImportOptionsRecord())
    let issues = try done(model).issues
    let photo = try #require(issues.first { $0.noteTitle == "Photo" })
    #expect(photo.noteId == lib.allNotes.first { $0.meta.title == "Photo" }?.meta.id && photo.noteId != nil)
    #expect(try #require(issues.first { $0.noteTitle == "Secret" }).noteId == nil)
}

@MainActor @Test func showImportLogCreatesInboxNote() async throws {
    let lib = await openLibrary()
    let model = ImportModel(library: lib, container: try container())
    #expect(await model.saveLog() == "")  // nothing to log yet
    await model.connectAppleNotes()
    await model.run(options: ImportOptionsRecord())
    let id = await model.saveLog()
    let log = try #require(lib.allNotes.first { $0.meta.id == id })
    #expect(log.meta.notebookId == nil && log.meta.title.hasPrefix("Import log "))
}

@MainActor @Test func importWithIssuesSavesLogOnce() async throws {
    let lib = await openLibrary()
    let model = ImportModel(library: lib, container: try container())  // one locked note: an issue
    await model.connectAppleNotes()
    await model.run(options: ImportOptionsRecord())
    let logs = { lib.allNotes.filter { $0.meta.title.hasPrefix("Import log ") } }
    let saved = try #require(logs().first)  // already there, without asking
    #expect(saved.meta.notebookId == nil)
    #expect(try await body(lib, saved.meta.id).contains("- Secret: Locked note skipped"))
    #expect(await model.saveLog() == saved.meta.id)
    #expect(await model.saveLog() == saved.meta.id)
    #expect(logs().count == 1)
}

@MainActor @Test func resetReturnsToConnectAndDropsTheScan() async throws {
    let model = ImportModel(library: await openLibrary(), container: try container())
    await model.connectAppleNotes()
    await model.reset()
    #expect(model.step == .connect && model.error == nil)
    await model.run(options: ImportOptionsRecord())  // nothing previewed: nothing happens
    #expect(model.step == .connect)
}

@MainActor @Test func unreadableMarkdownFolderDoesNotAskForFullDiskAccess() async throws {
    let dir = try tempDir()
    try FileManager.default.setAttributes([.posixPermissions: 0], ofItemAtPath: dir.path)
    defer { try? FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: dir.path) }
    let model = ImportModel(library: await openLibrary(), container: try tempDir())
    await model.chooseMarkdownFolder(dir)
    #expect(model.step == .connect && model.error != nil)
}

@MainActor @Test func cancelStopsBeforeNextNote() async throws {
    let lib = await openLibrary()
    let model = ImportModel(library: lib, container: try container())
    await model.connectAppleNotes()
    let watch = model.$step.sink { step in
        if case .running(1, _) = step { MainActor.assumeIsolated { model.cancel() } }
    }
    await model.run(options: ImportOptionsRecord())
    watch.cancel()
    #expect(try done(model).created == 1)
    #expect(imported(lib) == 1)
}

@MainActor @Test func secondRunImportsOnlyNewNotes() async throws {
    let lib = await openLibrary(), dir = try container()
    let model = ImportModel(library: lib, container: dir)
    await model.connectAppleNotes()
    #expect(model.accounts.map(\.name) == ["iCloud"])
    let first = try preview(model)
    #expect(first.notes == 3 && first.images == 1 && first.skippedLocked == 1 && first.trashedAvailable == 1)
    await model.run(options: ImportOptionsRecord())
    let r = try done(model)
    #expect(r.created == 3)
    #expect(r.issues.map(\.noteTitle) == ["Secret"])
    // The HEIC photo reached the vault, as a JPEG.
    let photo = try #require(lib.allNotes.first { $0.meta.title == "Photo" })
    let text = try await body(lib, photo.meta.id)
    let hash = try #require(text.firstMatch(of: /wm-img:\/\/([0-9a-f]{64})/)).1
    let bytes = try #require(await lib.image(String(hash)))
    #expect(bytes.starts(with: [0xFF, 0xD8, 0xFF]))

    // A new note turns up in Notes.
    var db: OpaquePointer?
    #expect(sqlite3_open(dir.appending(path: "NoteStore.sqlite").path, &db) == SQLITE_OK)
    #expect(sqlite3_exec(db, "UPDATE ZICCLOUDSYNCINGOBJECT SET ZMARKEDFORDELETION = 0", nil, nil, nil) == SQLITE_OK)
    sqlite3_close(db)
    await model.connectAppleNotes()
    #expect(try preview(model).alreadyImported == 3)
    await model.run(options: ImportOptionsRecord())
    #expect(try done(model).created == 1)
    #expect(imported(lib) == 4)
}

@MainActor @Test func includingRecentlyDeletedPutsThoseInTrash() async throws {
    let lib = await openLibrary()
    let model = ImportModel(library: lib, container: try container())
    await model.connectAppleNotes()
    await model.run(options: ImportOptionsRecord(includeTrashed: true))
    #expect(try done(model).created == 4)
    #expect(imported(lib) == 3 && lib.count(.trash) == 1)
}

@MainActor @Test func markdownFolderImportsAndSavesALog() async throws {
    let lib = await openLibrary(), dir = try tempDir()
    try "![missing](gone.png)".write(to: dir.appending(path: "Plan.md"), atomically: true, encoding: .utf8)
    let model = ImportModel(library: lib, container: dir.appending(path: "unused"))
    await model.chooseMarkdownFolder(dir)
    #expect(try preview(model).notes == 1)
    await model.run(options: ImportOptionsRecord())
    #expect(try done(model).issues.map(\.noteTitle) == ["Plan"])
    let id = await model.saveLog()
    let log = try await lib.run { try $0.note(id: id) }
    #expect(log.meta.title.hasPrefix("Import log 2") && log.meta.notebookId == nil)
    #expect(log.body.hasPrefix("Imported 1 note\n") && log.body.contains("- Plan: Image not found: gone.png"))
}
@MainActor @Test func importStartsReadingTheImportedMedia() async throws {
    let lib = await openLibrary(), dir = try tempDir()
    lib.transcriber = FakeTranscriber(text: "imported words")
    try wav(seconds: 1).write(to: dir.appending(path: "talk.wav"))
    try "![talk](talk.wav)".write(to: dir.appending(path: "Talk.md"), atomically: true, encoding: .utf8)
    let model = ImportModel(library: lib, container: dir.appending(path: "unused"))
    await model.chooseMarkdownFolder(dir)
    await model.run(options: ImportOptionsRecord())
    #expect(try done(model).created == 1)
    // The queue runs in the background: give it a few seconds.
    for _ in 0..<100 where try await !lib.run({ try $0.missingMediaText() }).isEmpty {
        try await Task.sleep(for: .milliseconds(50))
    }
    let note = try #require(lib.allNotes.first { $0.meta.title == "Talk" })
    let hash = try #require(try await body(lib, note.meta.id).firstMatch(of: /wm-audio:\/\/([0-9a-f]{64})/)).1
    #expect(await lib.transcript(noteId: note.meta.id, hash: String(hash))?.text == "imported words")
}
#endif
