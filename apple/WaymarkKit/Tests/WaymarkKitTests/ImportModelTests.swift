#if os(macOS)
import AppKit
import Combine
import Foundation
import ImageIO
import Network
import os
import SQLite3
import Testing
import UniformTypeIdentifiers
@testable import WaymarkKit

private func tempDir() throws -> URL {
    let dir = FileManager.default.temporaryDirectory.appending(path: "waymark-test-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    return dir
}

func writeHEIC(_ url: URL, width: Int, height: Int) throws {
    try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
    let ctx = try #require(CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
                                     space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue))
    ctx.setFillColor(red: 1, green: 0, blue: 0, alpha: 1)
    ctx.fill(CGRect(x: 0, y: 0, width: width, height: height))
    let dest = try #require(CGImageDestinationCreateWithURL(url as CFURL, UTType.heic.identifier as CFString, 1, nil))
    CGImageDestinationAddImage(dest, try #require(ctx.makeImage()), nil)
    #expect(CGImageDestinationFinalize(dest))
}

/// Width and height in pixels, and the type.
private func picture(_ data: Data) throws -> (type: UTType?, width: Int, height: Int) {
    let source = try #require(CGImageSourceCreateWithData(data as CFData, nil))
    let image = try #require(CGImageSourceCreateImageAtIndex(source, 0, nil))
    return (CGImageSourceGetType(source).flatMap { UTType($0 as String) }, image.width, image.height)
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
    let jpeg = try #require(jpegIfNeeded(try Data(contentsOf: url)))
    #expect(jpeg.starts(with: [0xFF, 0xD8, 0xFF]))
    let src = try #require(CGImageSourceCreateWithData(jpeg as CFData, nil))
    let image = try #require(CGImageSourceCreateImageAtIndex(src, 0, nil))
    #expect(image.width == 40 && image.height == 24)
    // Anything else is left for the core to read.
    #expect(jpegIfNeeded(Data("hi".utf8)) == nil)
    let bmp = try #require(NSBitmapImageRep(cgImage: image).representation(using: .bmp, properties: [:]))
    #expect(jpegIfNeeded(bmp)?.starts(with: [0xFF, 0xD8, 0xFF]) == true)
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
    #expect(try done(model).created == 1 && model.cancelled)
    #expect(imported(lib) == 1)
    // The log says it too, not only how many came in.
    #expect(try await body(lib, await model.saveLog()).contains("- Cancelled: The rest wasn't imported."))
}

/// Cancel during the last note: it is finished, and nothing is missing.
@MainActor @Test func cancelTooLateCancelsNothing() async throws {
    let lib = await openLibrary(), dir = try tempDir()
    try "One".write(to: dir.appending(path: "a.md"), atomically: true, encoding: .utf8)
    let model = ImportModel(library: lib, container: dir)
    await model.chooseMarkdownFolder(dir)
    let watch = model.$step.sink { step in
        if case .running(1, _) = step { MainActor.assumeIsolated { model.cancel() } }
    }
    await model.run(options: ImportOptionsRecord())
    watch.cancel()
    #expect(try done(model) == (1, []) && !model.cancelled)
}

/// Nobody sees Done then, and the next run passes over the notes that are here without a word.
@MainActor @Test func quittingEndsAnImportAndWritesItsLog() async throws {
    let lib = await openLibrary(), browser = Browser(library: lib)
    // With Always update a title that still has the cursor is waited for as well.
    let old = try await addNote(lib, "Old", ""), link = try await addNote(lib, "Link", "[[Old]]")
    await lib.setOnRename(.always)
    await browser.selectNote(old)
    browser.queueTitle("New", for: old)
    let hangs = try await FakeInkdrop([FakeInkdrop.note(1, "One", book: "book:gone"), FakeInkdrop.note(2, "![](inkdrop://file:slow)")])
    let model = ImportModel(library: lib, container: try tempDir())
    await model.connect(hangs)
    let run = Task { await model.run(options: ImportOptionsRecord()) }
    try await soon { hangs.seen.contains { $0.path.hasPrefix("/file:slow") } }
    let took = await ContinuousClock().measure {   // in the app's order
        async let imports: Void = lib.stopImports()
        await lib.finishRenames()
        await imports
    }
    #expect(took < .seconds(4))
    #expect(await lib.unsavedBeforeQuit() == nil)
    #expect(try await body(lib, link) == "[[New]]")
    // Already there, not only soon: Waymark quits now.
    let log = try #require(lib.allNotes.first { $0.meta.title.hasPrefix("Import log ") })
    let text = try await body(lib, log.meta.id)
    #expect(text.contains("- Cancelled: The rest wasn't imported.") && text.contains("- Note 1: "))
    #expect(imported(lib) == 2 + 1)
    await run.value
    #expect(lib.allNotes.filter { $0.meta.title.hasPrefix("Import log ") }.count == 1)
    await lib.stopImports()  // nothing to wait for
}

/// The window was closed: as quitting. Without anything to check the log still says that it was cut short.
@MainActor @Test func aClosedWindowEndsTheImportAndWritesItsLog() async throws {
    let lib = await openLibrary(), dir = try tempDir()
    for n in 1...3 { try "Text".write(to: dir.appending(path: "\(n).md"), atomically: true, encoding: .utf8) }
    let model = ImportModel(library: lib, container: dir)
    await model.chooseMarkdownFolder(dir)
    let watch = model.$step.sink { step in
        if case .running(1, _) = step { MainActor.assumeIsolated { model.cancel(unseen: true) } }
    }
    await model.run(options: ImportOptionsRecord())
    watch.cancel()
    #expect(imported(lib) == 1)
    let log = try #require(lib.allNotes.first { $0.meta.title.hasPrefix("Import log ") })
    #expect(try await body(lib, log.meta.id).contains("- Cancelled: The rest wasn't imported."))
}

/// The core keeps Inkdrop's password for as long as a scan is open.
@MainActor @Test func aPreviewThatFailsLetsGoOfWhatWasRead() async throws {
    let vault = tempVault(), lib = await openLibrary(vault), dir = try tempDir()
    try "Text".write(to: dir.appending(path: "a.md"), atomically: true, encoding: .utf8)
    var db: OpaquePointer?
    #expect(sqlite3_open(vault.appending(path: "index.sqlite").path, &db) == SQLITE_OK)
    #expect(sqlite3_exec(db, "ALTER TABLE notes RENAME TO away", nil, nil, nil) == SQLITE_OK)
    let model = ImportModel(library: lib, container: dir)
    await model.chooseMarkdownFolder(dir)
    #expect(model.step == .connect && model.error != nil && model.source == nil)
    #expect(sqlite3_exec(db, "ALTER TABLE away RENAME TO notes", nil, nil, nil) == SQLITE_OK)
    sqlite3_close(db)
    let next = try await lib.run { try $0.scanMarkdownFolder(path: dir.path) }.scanId
    for id in 1..<next {
        await #expect(throws: WaymarkError.self) { _ = try await lib.run { try $0.importPreview(scanId: id) } }
    }
}

@MainActor @Test func theSystemsWordsAreOnlyInTheLog() async throws {
    let lib = await openLibrary(), dir = try tempDir(), secret = dir.appending(path: "a.md")
    try "Text".write(to: secret, atomically: true, encoding: .utf8)
    try "Text".write(to: dir.appending(path: "b.md"), atomically: true, encoding: .utf8)
    try FileManager.default.setAttributes([.posixPermissions: 0], ofItemAtPath: secret.path)
    let model = ImportModel(library: lib, container: dir)
    await model.chooseMarkdownFolder(dir)
    await model.run(options: ImportOptionsRecord())
    #expect(try done(model).issues.map(\.words) == ["The file can't be read."])
    #expect(try await body(lib, await model.saveLog()).contains("(os error 13)"))

    // The same words as on Windows and Linux.
    for (theirs, ours) in [
        ("Io: No space left on device (os error 28). Import again.", "The disk is full. Import again."),
        ("Io: Input/output error (os error 5). Import again.", "The note can't be saved. Import again."),
        ("Permission denied (os error 13). Import again.", "The note can't be saved. Import again."),
        ("File not read: No such file or directory (os error 2)", "The file isn't there any more."),
        ("Folder not read: Permission denied (os error 13)", "The folder can't be read."),
        ("Image not imported: a.png (invalid: only PNG and JPEG)", "Image not imported: a.png (only PNG and JPEG)"),
        ("Image not found: gone.png", "Image not found: gone.png"),
    ] { #expect(plain(theirs) == ours) }
    #expect(ImportIssue(noteTitle: "", message: "", noteId: nil).title == "Untitled")
    // Inkdrop's stops say themselves how to go on.
    let inkdrop = "At “Trips”: Inkdrop gives no images. Check Inkdrop, or import again to go on without them"
    #expect(ImportIssue.stop(inkdrop, goOn: "Import again to go on: notes already here are skipped.").words == inkdrop + ".")
    #expect(plain("Io: No such file or directory (os error 2)", choosing: true) == "The folder isn't there any more.")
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
    #expect(model.already == 3)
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

@MainActor @Test func appleNotesPhotosKeepTheirSize() async throws {
    let lib = await openLibrary(), dir = try container()
    try writeHEIC(dir.appending(path: "Accounts/ACCOUNT-iCloud/Media/MEDIA-4/1_0/photo.heic"), width: 4400, height: 20)
    let model = ImportModel(library: lib, container: dir)
    await model.connectAppleNotes()
    #expect(model.source?.rootName == "From Apple Notes")
    await model.run(options: ImportOptionsRecord())
    #expect(try picture(try await media(lib, in: "Photo")).width == 4400)
}

// MARK: Pictures the vault takes no file of

@MainActor @Test func aFoldersPhotosKeepTheirSize() async throws {
    let lib = await openLibrary(), dir = try tempDir()
    try "![](large.heic)".write(to: dir.appending(path: "a.md"), atomically: true, encoding: .utf8)
    try writeHEIC(dir.appending(path: "large.heic"), width: 5000, height: 20)
    let model = ImportModel(library: lib, container: dir)
    await model.chooseMarkdownFolder(dir)
    await model.run(options: ImportOptionsRecord())
    #expect(try done(model) == (1, []))
    #expect(try picture(try await media(lib, in: "a")).width == 5000)
}

/// Fifty photos of a note would take 1.5 GB together.
@MainActor @Test func eachPictureIsStoredBeforeTheNext() async throws {
    let vault = tempVault(), lib = await openLibrary(vault), dir = try tempDir()
    try writeHEIC(dir.appending(path: "a.heic"), width: 40, height: 24)
    let heic = try Data(contentsOf: dir.appending(path: "a.heic"))
    let fake = try await FakeInkdrop([FakeInkdrop.note(1, "![](inkdrop://file:photo) ![](inkdrop://file:slow)")]) {
        $0 == "file:photo" ? FakeInkdrop.file(heic) : nil
    }
    let model = ImportModel(library: lib, container: dir)
    await model.connect(fake)
    let run = Task { await model.run(options: ImportOptionsRecord()) }
    try await soon { fake.seen.contains { $0.path.hasPrefix("/file:slow") } }
    #expect(try FileManager.default.contentsOfDirectory(atPath: vault.appending(path: "images").path).count == 1)
    model.cancel()
    await run.value
    #expect(try done(model) == (0, []))
}

/// The vault takes pictures up to 20 MB.
@Test func aPhotoTheVaultWouldRefuseGetsSmaller() throws {
    let (width, height) = (9000, 2400)
    var noise = Data(count: width * height * 4)
    noise.withUnsafeMutableBytes { arc4random_buf($0.baseAddress!, $0.count) }
    let provider = try #require(CGDataProvider(data: noise as CFData))
    let image = try #require(CGImage(width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: width * 4,
                                     space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue),
                                     provider: provider, decode: nil, shouldInterpolate: false, intent: .defaultIntent))
    let tiff = try #require(NSBitmapImageRep(cgImage: image).tiffRepresentation)
    let jpeg = try #require(jpegIfNeeded(tiff))
    let size = try picture(jpeg)
    #expect(jpeg.count <= 20 << 20 && size.type == .jpeg && size.width == 4096 && size.height == 1092)
}

/// ImageIO makes a black picture of what is missing, and says it went well.
@Test func aPhotoCutShortIsNoPhoto() throws {
    let url = try tempDir().appending(path: "a.heic")
    try writeHEIC(url, width: 400, height: 300)
    let whole = try Data(contentsOf: url)
    #expect(jpegIfNeeded(whole) != nil && jpegIfNeeded(whole + Data("SEFT, as some cameras add".utf8)) != nil)
    for part in [0.99, 0.9, 0.5] {
        #expect(jpegIfNeeded(whole.prefix(Int(Double(whole.count) * part))) == nil, "\(part)")
    }
    let jpeg = try #require(jpegIfNeeded(whole))
    let bmp = try #require(NSBitmapImageRep(data: jpeg)?.representation(using: .bmp, properties: [:]))
    #expect(jpegIfNeeded(bmp) != nil && jpegIfNeeded(bmp.prefix(bmp.count / 2)) == nil)
}

private func svg(_ attributes: String, _ inside: String = "<rect width='30' height='10' fill='red'/>") -> Data {
    Data("<?xml version='1.0'?>\n<svg xmlns='http://www.w3.org/2000/svg' xmlns:xlink='http://www.w3.org/1999/xlink' \(attributes)>\(inside)</svg>".utf8)
}

@MainActor @Test func drawingsBecomePNG() async throws {
    let drawings = Drawings()
    drawings.timeout = .seconds(60)
    defer { drawings.close() }
    func size(_ svg: Data) async throws -> [Int] {
        let shown = try picture(try #require(await drawings.png(svg)))
        #expect(shown.type == .png)
        return [shown.width, shown.height]
    }
    // Twice its size, for sharp lines, and it says so: it is shown at its own.
    #expect(try await size(svg("width='30' height='10'")) == [60, 20])
    let small = try #require(await drawings.png(svg("width='30' height='10'")))
    #expect(NSImage(data: small)?.size == NSSize(width: 30, height: 10))
    // Mermaid and Illustrator give no width in pixels.
    #expect(try await size(svg("width='100%' viewBox='0 0 400 100'")) == [800, 200])
    #expect(try await size(svg("viewBox='0 0 400 100'")) == [800, 200])
    #expect(try await size(svg("width='600' viewBox='0 0 400 100'")) == [1200, 300])
    // Formulas of MathJax.
    #expect(try await size(svg("width='38.27ex' height='5.8ex' viewBox='0 0 400 60'"))[0] > 400)
    #expect(try await size(svg("width='30000' height='10000' viewBox='0 0 30 10'")) == [8192, 2731])
    for none in [svg("viewBox='0 0 0 10'"), svg("viewBox='0 0 20000000 10'"), Data("<svg".utf8), Data("<p>not a drawing</p>".utf8)] {
        #expect(await drawings.png(none) == nil, "\(String(decoding: none, as: UTF8.self))")
    }
}

/// Two tries for each of a thousand drawings would take a night.
@MainActor @Test func withoutWebKitDrawingsAreListedAtOnce() async throws {
    let drawings = Drawings()
    drawings.timeout = .microseconds(1)
    #expect(await drawings.png(svg("width='30' height='10'")) == nil)
    drawings.timeout = .seconds(60)
    #expect(await drawings.png(svg("width='30' height='10'")) == nil)
}

/// What AppKit leaves out, draws elsewhere or shows although it is hidden.
@MainActor @Test func drawingsAreWhole() async throws {
    let drawings = Drawings()
    drawings.timeout = .seconds(60)
    defer { drawings.close() }
    /// Whether there is red at a point of the drawing.
    func red(_ x: Int, _ y: Int, _ inside: String) async throws -> Bool {
        let png = try #require(await drawings.png(svg("width='100' height='100'", inside)))
        let color = try #require(NSBitmapImageRep(data: png)?.colorAt(x: x * 2, y: y * 2))
        return color.redComponent > 0.8 && color.greenComponent < 0.3 && color.alphaComponent > 0.8
    }
    let arrow = """
        <marker id='m' markerWidth='20' markerHeight='20' refX='0' refY='10' markerUnits='userSpaceOnUse'>\
        <rect width='20' height='20' fill='red'/></marker><path d='M10 50 L50 50' stroke='blue' marker-end='url(#m)'/>
        """
    #expect(try await red(60, 45, arrow))
    #expect(try await !red(50, 50, "<rect width='100' height='100' fill='red' style='display:none'/><rect width='1' height='1'/>"))
    #expect(try await red(50, 50, "<switch><rect width='100' height='100' fill='red'/></switch>"))
    let lines = "<text x='0' y='20' font-size='40' fill='red'><tspan x='0' dy='0'>█</tspan><tspan x='0' dy='60'>█</tspan></text>"
    #expect(try await red(8, 70, lines))
    let label = "<foreignObject width='100' height='100'><div xmlns='http://www.w3.org/1999/xhtml' style='background:red;height:100px'>Hi</div></foreignObject>"
    #expect(try await red(50, 90, label))
}

/// It would only be missing: the page loads nothing.
@Test func aDrawingWithAnotherFileInItIsListed() throws {
    let dot = "data:image/png;base64,iVBORw0KGgo="
    #expect(isDrawing(svg("", "<image width='9' height='9' href='\(dot)'/><a href='x'/>")))
    for half in ["<image width='9' height='9' xlink:href = \"map.png\"/>", "<image\nhref='http://example.com/a.png' width='9' height='9'/>"] {
        #expect(!isDrawing(svg("", half)))
    }
    #expect(!isDrawing(Data("\u{89}PNG".utf8)))
    // One made to be slow: this took half a minute, and 20 MB of it days.
    let took = ContinuousClock().measure { _ = isDrawing(svg("", String(repeating: "<image ", count: 10_000))) }
    #expect(took < .seconds(5))
}

/// Eight levels of ten: a hundred million shapes.
private let endless = svg("width='30' height='10'", "<defs><rect id='a0' width='1' height='1'/>" + (1...8).map { n in
    "<g id='a\(n)'>" + (0..<10).map { "<use href='#a\(n - 1)' x='\($0)'/>" }.joined() + "</g>"
}.joined() + "</defs><use href='#a8'/>")

@MainActor @Test func aDrawingThatNeverEndsHoldsNothingUp() async throws {
    let drawings = Drawings()
    drawings.timeout = .seconds(3)
    #expect(await drawings.png(endless) == nil)
    // The next one is drawn: that page is gone.
    drawings.timeout = .seconds(60)
    #expect(await drawings.png(svg("width='30' height='10'")) != nil)
    // Cancel ends it at once.
    let late = Task { await drawings.png(endless) }
    try await Task.sleep(for: .milliseconds(200))
    let clock = ContinuousClock()
    #expect(await clock.measure { drawings.close(); _ = await late.value } < .seconds(2))
}

@MainActor @Test func aFoldersDrawingsAreImported() async throws {
    let lib = await openLibrary(), dir = try tempDir()
    for (name, inside) in [("good", "<rect width='9' height='9'/>"), ("half", "<image href='x.png' width='9' height='9'/>")] {
        try "![](\(name).svg)".write(to: dir.appending(path: "\(name).md"), atomically: true, encoding: .utf8)
        try svg("width='30' height='10'", inside).write(to: dir.appending(path: "\(name).svg"))
    }
    let model = ImportModel(library: lib, container: dir)
    await model.chooseMarkdownFolder(dir)
    await model.run(options: ImportOptionsRecord())
    let r = try done(model)
    #expect(r.created == 2 && r.issues.map(\.noteTitle) == ["half"])
    #expect(try picture(try await media(lib, in: "good")).width == 60)
}

// MARK: Folders and vaults

@MainActor @Test func aVaultIsNamedByTheCore() async throws {
    let lib = await openLibrary(), vault = try tempDir().appending(path: "Second brain")
    try FileManager.default.createDirectory(at: vault.appending(path: ".obsidian"), withIntermediateDirectories: true)
    try "Text".write(to: vault.appending(path: "Plan.md"), atomically: true, encoding: .utf8)
    let model = ImportModel(library: lib, container: try tempDir())
    await model.chooseMarkdownFolder(vault)
    let root = try #require(model.source?.rootName)
    #expect(root == "From Second brain" && model.source?.version == nil)
    await model.run(options: ImportOptionsRecord(rootName: root))
    #expect(lib.notebooks.map(\.name) == ["From Second brain"])
    let note = try #require(lib.allNotes.first { $0.meta.title == "Plan" })
    let versions = try await lib.run { try $0.history(id: note.meta.id, before: nil) }
    #expect(versions.map(versionWho) == ["Imported from Obsidian"])
}

@MainActor @Test func aFolderThatMayNotBeReadSaysWhatToDo() async throws {
    let dir = try tempDir()
    try FileManager.default.setAttributes([.posixPermissions: 0], ofItemAtPath: dir.path)
    defer { try? FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: dir.path) }
    let model = ImportModel(library: await openLibrary(), container: try tempDir())
    await model.chooseMarkdownFolder(dir)
    #expect(model.error == "Waymark may not read this folder. Allow it in System Settings › Privacy & Security › Files and Folders, then choose the folder again.")
}

@MainActor @Test func aStoppedImportSaysHowToGoOn() async throws {
    let lib = await openLibrary(), dir = try tempDir().appending(path: "Trips")
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    try "![](gone.png)".write(to: dir.appending(path: "a.md"), atomically: true, encoding: .utf8)
    for name in ["b", "c"] {
        try "![](\(name).heic) ![](gone.png)".write(to: dir.appending(path: "\(name).md"), atomically: true, encoding: .utf8)
        try writeHEIC(dir.appending(path: "\(name).heic"), width: 40, height: 24)
    }
    let model = ImportModel(library: lib, container: dir)
    await model.chooseMarkdownFolder(dir)
    #expect(try preview(model).notes == 3)
    let aside = dir.deletingLastPathComponent().appending(path: "aside")
    let watch = model.$step.sink { step in
        if case .running(1, _) = step { try? FileManager.default.moveItem(at: dir, to: aside) }
    }
    await model.run(options: ImportOptionsRecord())
    watch.cancel()
    let stopped = try done(model)
    // First, on screen and in the log: a long list hides its end.
    #expect(stopped.created == 1 && stopped.issues.map(\.noteTitle) == ["Import stopped", "a"])
    let stop = try #require(stopped.issues.first?.message)
    #expect(stop.contains("Trips") && stop.hasSuffix(". Import again to go on: notes already here are skipped."))
    #expect(try await body(lib, await model.saveLog()).contains("## Things to check\n\n- Import stopped: "))

    // As it says: the rest comes, and nothing twice.
    try FileManager.default.moveItem(at: aside, to: dir)
    await model.chooseMarkdownFolder(dir)
    #expect(try preview(model).alreadyImported == 1)
    await model.run(options: ImportOptionsRecord())
    #expect(try done(model).created == 2)
    #expect(lib.allNotes.map(\.meta.title).filter { $0.count == 1 }.sorted() == ["a", "b", "c"])
    #expect(try picture(try await media(lib, in: "c")).type == .jpeg)
}

// MARK: Inkdrop

/// A server on this Mac that plays Inkdrop: `mia`, `hunter2`.
private final class FakeInkdrop: Sendable {
    let url: String
    /// Path and query of each request, and whether it came with a password.
    private let log = OSAllocatedUnfairLock(initialState: [(path: String, password: Bool)]())
    var seen: [(path: String, password: Bool)] { log.withLock { $0 } }
    private let listener: NWListener

    static let file: @Sendable (Data) -> String? = {
        #"{"name": "x", "_attachments": {"index": {"data": "\#($0.base64EncodedString())"}}}"#
    }

    static func note(_ n: Int, _ body: String, book: String = "book:a") -> String {
        #"{"_id": "note:\#(n)", "title": "Note \#(n)", "body": "\#(body)", "bookId": "\#(book)", "status": "active", "tags": ["tag:t"], "createdAt": 1, "updatedAt": 2}"#
    }

    /// `file` gives the answer for a file id; nil: it never comes.
    /// `late`: seconds until `/notes` comes.
    init(_ notes: [String], late: Double = 0, file: @escaping @Sendable (String) -> String? = { _ in nil }) async throws {
        let parameters = NWParameters.tcp
        parameters.requiredLocalEndpoint = .hostPort(host: "127.0.0.1", port: .any)
        listener = try NWListener(using: parameters)
        let right = "Basic " + Data("mia:hunter2".utf8).base64EncodedString()
        listener.newConnectionHandler = { [log] connection in
            connection.start(queue: .global())
            // The requests are small: one read holds each.
            connection.receive(minimumIncompleteLength: 1, maximumLength: 65536) { data, _, _, _ in
                let lines = String(decoding: data ?? Data(), as: UTF8.self).components(separatedBy: "\r\n")
                let uri = String(lines[0].split(separator: " ").dropFirst().first ?? "")
                let password = lines.first { $0.lowercased().hasPrefix("authorization:") }
                log.withLock { $0.append((uri, password != nil)) }
                let path = String(uri.split(separator: "?").first ?? "")
                var status = "200 OK", body: String? = "[]"
                let first = !uri.contains("skip=") || uri.contains("skip=0")
                if password?.hasSuffix(right) != true { status = "401 Unauthorized" }
                else if path == "/" { body = #"{"version": "5.11.0", "ok": true}"# }
                else if path == "/books", first { body = #"[{"_id": "book:a", "name": "Work"}]"# }
                else if path == "/tags", first { body = #"[{"_id": "tag:t", "name": "idea", "color": "blue"}]"# }
                else if path == "/notes", first { body = "[" + notes.joined(separator: ",") + "]" }
                else if path.hasPrefix("/file:") { body = file(String(path.dropFirst())) }
                guard let body else { return }
                let answer = "HTTP/1.1 \(status)\r\nContent-Type: application/json\r\nContent-Length: \(body.utf8.count)\r\nConnection: close\r\n\r\n\(body)"
                DispatchQueue.global().asyncAfter(deadline: .now() + (path == "/notes" ? late : 0)) {
                    connection.send(content: Data(answer.utf8), completion: .contentProcessed { _ in connection.cancel() })
                }
            }
        }
        listener.start(queue: .global())
        while listener.state != .ready { try await Task.sleep(for: .milliseconds(5)) }
        url = "http://127.0.0.1:\(listener.port!.rawValue)"
    }
    /// Nothing answers from here on.
    func quit() { listener.cancel() }
    var isClosed: Bool { listener.state == .cancelled }
    deinit { listener.cancel() }
}

extension ImportModel {
    fileprivate func connect(_ inkdrop: FakeInkdrop) async {
        await connectInkdrop(address: inkdrop.url, user: "mia", password: "hunter2")
    }
}

/// The only image in the note called `title`.
@MainActor private func media(_ lib: Library, in title: String) async throws -> Data {
    let note = try #require(lib.allNotes.first { $0.meta.title == title })
    let hash = try #require(try await body(lib, note.meta.id).firstMatch(of: /wm-img:\/\/([0-9a-f]{64})/)).1
    return try #require(await lib.image(String(hash)))
}

@MainActor func soon(_ done: () -> Bool) async throws {
    let end = ContinuousClock.now + .seconds(20)
    while !done() {
        try #require(ContinuousClock.now < end)
        try await Task.sleep(for: .milliseconds(5))
    }
}

@MainActor @Test func inkdropErrorsShowOnConnect() async throws {
    let fake = try await FakeInkdrop([])
    let model = ImportModel(library: await openLibrary(), container: try tempDir())
    let elsewhere = "The address must be on this computer, like http://localhost:19840"
    // The second would reach the fake, if anything were sent.
    for address in ["http://example.com", fake.url + "/path"] {
        await model.connectInkdrop(address: address, user: "mia", password: "hunter2")
        #expect(model.step == .connect && model.error == elsewhere && model.source == nil)
    }
    #expect(fake.seen.isEmpty)
    await model.connectInkdrop(address: fake.url, user: "mia", password: "wrong")
    #expect(model.step == .connect && model.error == "Username or password is wrong")
    fake.quit()
    try await soon { fake.isClosed }
    await model.connect(fake)
    #expect(model.step == .connect && model.error == "Can't connect. Is Inkdrop open with its local server on?")
}

@MainActor @Test func inkdropFromConnectToDone() async throws {
    let lib = await openLibrary(), dir = try tempDir()
    try writeHEIC(dir.appending(path: "a.heic"), width: 40, height: 24)
    let heic = try Data(contentsOf: dir.appending(path: "a.heic"))
    let svg = Data("<svg xmlns='http://www.w3.org/2000/svg' width='30' height='10'><rect width='30' height='10'/></svg>".utf8)
    let fake = try await FakeInkdrop([
        FakeInkdrop.note(1, "![](inkdrop://file:photo)"), FakeInkdrop.note(2, "![](inkdrop://file:drawing)"),
        FakeInkdrop.note(3, "Old", book: "trash"),
    ]) { FakeInkdrop.file($0 == "file:photo" ? heic : svg) }
    let model = ImportModel(library: lib, container: dir)
    await model.connect(fake)
    let found = try preview(model)
    #expect(found.notes == 2 && found.trashedAvailable == 1)
    #expect(model.source?.version == "5.11.0" && model.source?.rootName == "From Inkdrop" && model.source?.trashed == 1)
    let id = try #require(model.source?.scanId)
    var totals: [Int] = []
    let watch = model.$step.sink { if case .running(_, let total) = $0 { totals.append(total) } }
    await model.run(options: ImportOptionsRecord(rootName: "From Inkdrop", includeTrashed: true))
    watch.cancel()
    #expect(try done(model) == (3, []))
    #expect(Set(totals) == [3])
    #expect(lib.count(.trash) == 1 && lib.tags.map(\.name) == ["idea"])
    #expect(try picture(try await media(lib, in: "Note 1")).type == .jpeg)
    #expect(try picture(try await media(lib, in: "Note 2")).type == .png)
    // The core let go of the connection, and of the password with it.
    #expect(model.source == nil)
    await #expect(throws: WaymarkError.self) { _ = try await lib.run { try $0.importPreview(scanId: id) } }
}

@MainActor @Test func cancelDoesntWaitForAnImage() async throws {
    let lib = await openLibrary(), b = Browser(library: lib)
    let notes = [FakeInkdrop.note(1, "One"), FakeInkdrop.note(2, "![](inkdrop://file:slow)")]
    let hangs = try await FakeInkdrop(notes)
    let model = ImportModel(library: lib, container: try tempDir())
    await b.createNote()
    let typed = try #require(b.selectedNoteId)
    await model.connect(hangs)
    let run = Task { await model.run(options: ImportOptionsRecord()) }
    try await soon { hangs.seen.contains { $0.path.hasPrefix("/file:") } }
    // Typing is saved while Inkdrop keeps the import waiting.
    let clock = ContinuousClock()
    #expect(await clock.measure { await b.edit(text: "typed meanwhile") } < .seconds(4))
    #expect(try await body(lib, typed) == "typed meanwhile")
    #expect(model.step == .running(done: 1, total: 2))
    #expect(await clock.measure { model.cancel(); await run.value } < .seconds(4))
    // The note that waited isn't there without its image. It isn't an issue either.
    #expect(try done(model) == (1, []))
    #expect(!lib.allNotes.contains { $0.meta.title == "Note 2" })

    // The next run brings it, whole.
    let png = try #require(Data(base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="))
    let answers = try await FakeInkdrop(notes) { _ in FakeInkdrop.file(png) }
    await model.connect(answers)
    await model.run(options: ImportOptionsRecord())
    #expect(try done(model) == (1, []))
    #expect(try await media(lib, in: "Note 2") == png)
    #expect(lib.count(.allNotes) == 3)
}

/// The notes are all here by then.
@MainActor @Test func cancelWhileTheLogIsWrittenCancelsNothing() async throws {
    let lib = await openLibrary(), dir = try tempDir()
    try "![](gone.png)".write(to: dir.appending(path: "a.md"), atomically: true, encoding: .utf8)
    let model = ImportModel(library: lib, container: dir)
    await model.chooseMarkdownFolder(dir)
    let watch = model.$step.sink { step in
        guard case .running(1, 1) = step else { return }
        // Once the loop is over.
        Task { while model.source != nil { await Task.yield() }; model.cancel() }
    }
    await model.run(options: ImportOptionsRecord())
    watch.cancel()
    #expect(!model.cancelled && lib.allNotes.count == 2)
    #expect(try done(model).created == 1)
    #expect(try await !body(lib, await model.saveLog()).contains("Cancelled"))
}

@MainActor @Test func aClosedSheetLetsGoOfWhatItWasReading() async throws {
    let lib = await openLibrary(), dir = try tempDir()
    try "Text".write(to: dir.appending(path: "a.md"), atomically: true, encoding: .utf8)
    let model = ImportModel(library: lib, container: dir)
    let fake = try await FakeInkdrop([FakeInkdrop.note(1, "One")], late: 0.5)
    let reading = Task { await model.connect(fake) }
    try await soon { fake.seen.contains { $0.path.hasPrefix("/notes") } }
    await model.reset()
    await reading.value
    #expect(model.step == .connect && model.source == nil && model.error == nil)
    // Ids count up: every scan before this one is closed, the late one too.
    let next = try await lib.run { try $0.scanMarkdownFolder(path: dir.path) }.scanId
    for id in 1..<next {
        await #expect(throws: WaymarkError.self) { _ = try await lib.run { try $0.importPreview(scanId: id) } }
    }
}
#endif
