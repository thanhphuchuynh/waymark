import Foundation
import Testing
@testable import WaymarkKit

/// A library that can lock (fake Face ID, keys in memory) and another device syncing with it.
@MainActor
private func lockingPair() async throws -> (Library, Library) {
    let folder = FileManager.default.temporaryDirectory.appending(path: "waymark-sync-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    let phone = Library(defaults: suite(), notifications: FakeNotificationCenter(auth: .allowed),
                        biometrics: FakeBiometricGate(available: true, result: true), lockKeychain: MemoryLockKeychain())
    await phone.open(dataDir: tempVault(), keychain: false)
    let mac = await openLibrary()
    let key = try await phone.runNetwork { try $0.syncSetup(folder: folder.path, passphrase: "correct horse") }
    try await mac.runNetwork { try $0.syncUnlock(folder: folder.path, secret: key) }
    await phone.refresh(); await mac.refresh()
    return (phone, mac)
}

/// A locked note open on the phone, its key held, that the Mac then deletes for good.
@MainActor
private func purgedElsewhere(history: Bool, before: (Library, Browser, String) -> Void = { _, _, _ in }) async throws -> (Library, Browser, String, HistoryModel?) {
    let (phone, mac) = try await lockingPair()
    let b = Browser(library: phone)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    await b.edit(text: "secret words")
    _ = try await phone.setUpLock(password: "correct horse", hint: nil, vaultRecoveryKey: nil)
    try await phone.lockNote(id)
    await b.selectNote(id)
    var model: HistoryModel?
    if history {
        b.showHistory()
        model = try #require(b.history)
        await model?.load()
        #expect(model?.text == "secret words")
    }
    #expect(b.openNote?.body == "secret words")
    before(phone, b, id)
    await phone.syncRound()
    await mac.syncRound()
    try await mac.run { _ = try $0.trashNote(id: id); _ = try $0.emptyTrash() }
    // The purge can take a second round to arrive.
    for _ in 0..<5 where phone.allNotes.contains(where: { $0.meta.id == id }) {
        await mac.syncRound()
        await phone.syncRound()
    }
    await b.flush()
    #expect(!phone.allNotes.contains { $0.meta.id == id })
    return (phone, b, id, model)
}

@MainActor @Test func goneLockedNoteLeavesNoHistory() async throws {
    let (_, b, id, model) = try await purgedElsewhere(history: true)
    #expect(b.history == nil)
    #expect(model?.text == "" && model?.lines.isEmpty == true && model?.versions.isEmpty == true)
    #expect(b.openNote == nil && b.latestText(for: id) == nil && b.links.isEmpty)
}

/// As at a lock: its editor is there a moment longer than the first drop, and may still ask for a picture.
@MainActor @Test func goneLockedNoteLeavesNoPictures() async throws {
    let key = Renderer.Key(kind: .inline, source: "x^2", dark: false)
    var caller: CheckedContinuation<Renderer.Outcome?, Never>?, stillOpen = false
    let editor = Task { await withCheckedContinuation { caller = $0 } }
    while caller == nil { await Task.yield() }
    let (phone, b, _, _) = try await purgedElsewhere(history: false) { phone, b, id in
        phone.renderer.timeout = .seconds(60)   // the Mac may be busy
        phone.onRefresh = {
            guard let asking = caller, !phone.allNotes.contains(where: { $0.meta.id == id }) else { return }
            (caller, stillOpen) = (nil, b.openNote != nil)
            phone.renderer.ask(key, asking)
        }
    }
    #expect(await editor.value == nil)
    #expect(stillOpen && b.openNote == nil)
    #expect(phone.renderer.cached(key) == nil && phone.renderer.drawn == 0)
}

@MainActor @Test func goneLockedNoteLeavesNoOpenText() async throws {
    let (_, b, id, _) = try await purgedElsewhere(history: false)
    #expect(b.openNote == nil && b.latestText(for: id) == nil && b.pendingReload == nil)
}

/// Typing the deleted note can't take stays in the editor, as before.
@MainActor @Test func goneNoteKeepsTypingThatCantBeSaved() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    await b.edit(text: "first")
    await lib.refresh()
    try await lib.run { _ = try $0.trashNote(id: id); _ = try $0.emptyTrash() }
    b.type(text: "first, typed late", in: id)
    await lib.refresh()
    await b.flush()
    #expect(b.latestText(for: id) == "first, typed late" && b.openNote != nil)
}

@MainActor @Test func newNoteIsNotTakenForGone() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    await b.createNote()
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    await lib.refresh()
    await b.flush()
    #expect(b.openNote?.meta.id == id)
}

@MainActor @Test func trashedNoteIsNotGone() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    await b.edit(text: "kept")
    await lib.refresh()
    b.showHistory()
    let h = try #require(b.history)
    await h.load()
    try await lib.run { _ = try $0.trashNote(id: id) }
    await lib.refresh()
    await b.flush()
    #expect(b.openNote?.meta.id == id && b.history != nil && h.text == "kept")
}

/// A library that can lock, with no sync: the tests below delete in its own core.
@MainActor
private func lockingLibrary() async throws -> Library {
    let lib = Library(defaults: suite(), notifications: FakeNotificationCenter(auth: .allowed),
                      biometrics: FakeBiometricGate(available: true, result: true), lockKeychain: MemoryLockKeychain())
    await lib.open(dataDir: tempVault(), keychain: false)
    _ = try await lib.setUpLock(password: "correct horse", hint: nil, vaultRecoveryKey: nil)
    return lib
}

@MainActor
private func lockedNote(_ lib: Library, _ b: Browser, _ text: String = "secret words") async throws -> String {
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    await b.edit(text: text)
    try await lib.lockNote(id)
    await b.selectNote(id)
    return id
}

/// Deleted for good behind the library's back, as a sync round does.
private func purge(_ lib: Library, _ id: String) async throws {
    try await lib.run { _ = try $0.trashNote(id: id); _ = try $0.emptyTrash() }
}

private let deletedSentence = "This note was deleted on another device. Copy your text to keep it."

/// Back from a version's page straight to Note Info closes the history without its page going.
@MainActor @Test func aLockEmptiesAClosedHistory() async throws {
    let lib = try await lockingLibrary(); let b = Browser(library: lib)
    _ = try await lockedNote(lib, b)
    b.showHistory()
    let h = try #require(b.history)
    await h.load()
    b.closeHistory()
    #expect(h.text == "secret words")
    await lib.lockNow()
    #expect(h.text == "" && h.lines.isEmpty && h.versions.isEmpty)
}

@MainActor @Test func goneLockedNoteOpenedEarlierLeavesNothing() async throws {
    let lib = try await lockingLibrary(); let b = Browser(library: lib)
    let id = try await lockedNote(lib, b)
    await b.edit(text: "secret words, more")
    await b.createNote()
    lib.imageCache.setObject(Data([1]) as NSData, forKey: "picture")
    #expect(b.latestText(for: id) != nil)
    try await purge(lib, id)
    await lib.refresh()
    await b.flush()
    #expect(b.latestText(for: id) == nil && lib.imageCache.object(forKey: "picture") == nil)
}

@MainActor @Test func goneLockedNoteStopsItsRecording() async throws {
    let lib = try await lockingLibrary(); let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    let data = wav(seconds: 2)
    let hash = try await lib.run { try $0.addMedia(bytes: data).hash }
    await b.edit(text: "[take](wm-audio://\(hash))")
    try await lib.lockNote(id)
    await b.selectNote(id)
    await lib.audio.toggle(hash: hash)
    #expect(lib.audio.current == hash)
    try await purge(lib, id)
    await lib.refresh()
    #expect(lib.audio.current == nil)
}

@MainActor @Test func goneNoteSaysItsTypingIsNotSaved() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    await b.edit(text: "first")
    await lib.refresh()
    try await purge(lib, id)
    b.type(text: "first, typed late", in: id)
    #expect(await lib.unsavedBeforeQuit() == deletedSentence)
    #expect(b.latestText(for: id) == "first, typed late")
    await b.createNote()   // left the page: still not saved, still said
    #expect(await lib.unsavedBeforeQuit() == deletedSentence)
}

/// As a note that is locked away: kept, not shown without a key, back after unlocking.
@MainActor @Test func goneLockedNoteKeepsUnsavedTypingBehindTheLock() async throws {
    let lib = try await lockingLibrary(); let b = Browser(library: lib)
    let id = try await lockedNote(lib, b)
    try await purge(lib, id)
    b.type(text: "secret words, typed late", in: id)
    await lib.refresh()
    await b.flush()
    #expect(!lib.lockedAway.contains(id) && b.lockedNote == nil && lib.saveError == deletedSentence)
    await lib.lockNow()
    // What the Mac shows in place of the editor, though the note is in no list.
    #expect(b.lockedNote?.id == id)
    #expect(lib.lockedAway.contains(id) && lib.saveError == deletedSentence)
    await lib.refresh()
    #expect(lib.lockedAway.contains(id) && b.lockedNote?.id == id)
    try await lib.unlock(password: "correct horse")
    await b.flush()
    #expect(!lib.lockedAway.contains(id) && b.lockedNote == nil && b.latestText(for: id) == "secret words, typed late")
}

/// The text is what was saved last, so nothing is unsaved: the lock takes it from the screen.
@MainActor @Test func goneLockedNoteWithALetterTypedAndTakenBackGoesWithTheLock() async throws {
    let lib = try await lockingLibrary(); let b = Browser(library: lib)
    let id = try await lockedNote(lib, b)
    try await purge(lib, id)
    b.type(text: "secret wordsx", in: id)
    await lib.refresh()
    await b.flush()
    b.type(text: "secret words", in: id)
    await b.flush()
    #expect(b.openNote != nil)
    await lib.lockNow()
    await b.flush()
    #expect(b.openNote == nil && b.latestText(for: id) == nil && b.lockedNote == nil)
    await lib.refresh()
    await b.flush()
    #expect(b.openNote == nil && b.latestText(for: id) == nil && lib.saveError == nil)
}

/// The two lists are read one after the other: a note can fall between them.
@MainActor @Test func aNoteStillThereIsNotTakenForGone() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    await b.edit(text: "here")
    b.libraryRefreshed(justLocked: [], gone: [id])
    await b.flush()
    #expect(b.openNote?.body == "here" && b.latestText(for: id) == "here")
}

/// The window's alert says it once, and the question at quit in the same words.
@MainActor @Test func goneNoteTypedInGivesOneMessage() async throws {
    for titleFirst in [false, true] {
        let lib = await openLibrary(); let b = Browser(library: lib)
        await b.createNote()
        let id = try #require(b.selectedNoteId)
        await b.edit(text: "first")
        await lib.refresh()
        try await purge(lib, id)
        if titleFirst { b.queueTitle("Plan", for: id) }
        b.type(text: "first, typed late", in: id)
        await b.flush()
        #expect(lib.actionError == deletedSentence)
        lib.actionError = nil   // the window took it
        await lib.refresh()
        b.type(text: "first, typed later", in: id)
        b.queueTitle("Plans", for: id)
        await b.flush()
        await lib.refresh()
        #expect(lib.actionError == nil && lib.saveError == deletedSentence)
        #expect(b.latestText(for: id) == "first, typed later")
    }
}

/// Not typed in, it just goes.
@MainActor @Test func goneNoteNotTypedInGivesNoMessage() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    await b.edit(text: "first")
    await lib.refresh()
    try await purge(lib, id)
    await lib.refresh()
    await b.flush()
    #expect(b.openNote == nil && lib.actionError == nil && lib.saveError == nil)
}

/// Its file can't be removed here yet, so it is still in the Trash: typing in it is said the same
/// way, and asked about at quit.
@MainActor @Test func goneNoteWhoseFileIsStuckSaysTheSame() async throws {
    let dir = tempVault()
    let lib = Library(defaults: suite()); let b = Browser(library: lib)
    await lib.open(dataDir: dir, keychain: false)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    await b.edit(text: "first")
    try await lib.run { _ = try $0.trashNote(id: id); _ = $0.saveNow() }
    let notes = dir.appending(path: "notes").path
    try FileManager.default.setAttributes([.posixPermissions: 0o500], ofItemAtPath: notes)
    defer { try? FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: notes) }
    _ = try? await lib.run { try $0.emptyTrash() }
    await lib.refresh()
    #expect(lib.allNotes.contains { $0.meta.id == id && $0.meta.trashed })
    b.type(text: "first, typed late", in: id)
    await b.flush()
    #expect(lib.actionError == deletedSentence)
    #expect(await lib.unsavedBeforeQuit() == deletedSentence)
}
