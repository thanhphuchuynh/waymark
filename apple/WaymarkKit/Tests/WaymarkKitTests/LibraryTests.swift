import Foundation
import Testing
@testable import WaymarkKit

@MainActor
func openLibrary(_ dir: URL = tempVault()) async -> Library {
    let lib = Library(defaults: UserDefaults(suiteName: "waymark-test-\(UUID().uuidString)")!)
    await lib.open(dataDir: dir, keychain: false)
    return lib
}

@MainActor
func body(_ lib: Library, _ id: String) async throws -> String {
    try await lib.run { try $0.note(id: id).body }
}

@MainActor @Test func firstLaunchThenStartWriting() async {
    let lib = await openLibrary()
    #expect(lib.phase == .firstLaunch)
    let b = Browser(library: lib)
    lib.markStarted()
    await b.createNote()
    #expect(lib.phase == .ready)
    #expect(b.selectedNoteId != nil)
    #expect(lib.count(.allNotes) == 1)
}

@MainActor @Test func editsGoToTheNoteTheyWereTypedIn() async throws {
    let lib = await openLibrary()
    let b = Browser(library: lib)
    await b.createNote()
    let a = try #require(b.selectedNoteId)
    await b.edit(text: "one")
    await b.createNote()
    let c = try #require(b.selectedNoteId)
    await b.edit(text: "two")
    #expect(a != c)
    #expect(try await body(lib, a) == "one")
    #expect(try await body(lib, c) == "two")
}

@MainActor @Test func openNoteBodyFollowsSavedEdits() async throws {
    let lib = await openLibrary()
    let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    await b.edit(text: "milk")
    #expect(b.openNote?.body == "milk")
    let saved = try await lib.run { try $0.note(id: id).version }
    #expect(b.openNote?.version == saved)
}

/// The list's warning comes with the click that shows no note, not at the next start.
@MainActor @Test func openingADamagedNoteSaysSo() async throws {
    let dir = tempVault(), copy = tempVault()
    let first = await openLibrary(dir)
    let b1 = Browser(library: first)
    await b1.createNote()
    let id = try #require(b1.selectedNoteId)
    await b1.edit(text: "zanzibar")
    await first.saveNow()
    try FileManager.default.copyItem(at: dir, to: copy)
    let file = copy.appending(path: "notes/\(id).loro")
    try Data().write(to: file)
    let lib = await openLibrary(copy)
    let b = Browser(library: lib)
    #expect(lib.unreadable.isEmpty)
    await b.selectNote(id)
    #expect(b.openNote == nil && lib.unreadable == [id])
    await b.edit(text: "typed into nothing")
    #expect(try Data(contentsOf: file).isEmpty, "left as it was")
}

@MainActor @Test func searchIsScopedToTheSelection() async throws {
    let lib = await openLibrary()
    let b = Browser(library: lib)
    await lib.createNotebook(name: "Work", parent: nil)
    let work = try #require(lib.notebooks.first?.id)
    await lib.createNotebook(name: "waymark", parent: work)
    let sub = try #require(lib.notebooks.first?.children.first?.id)
    await b.select(.notebook(sub))
    await b.createNote()
    await b.setTitle("sync plan")
    await b.select(.inbox)
    await b.createNote()
    await b.setTitle("sync notes")
    await b.select(.notebook(work))
    await b.setQuery("sync")
    #expect(b.visibleNotes.map(\.meta.title) == ["sync plan"])
    await b.searchEverywhere()
    #expect(Set(b.visibleNotes.map(\.meta.title)) == ["sync plan", "sync notes"])
}

@MainActor @Test func openingAHeldVaultIsVaultInUse() async throws {
    let dir = tempVault()
    let holder = try VaultStore(dataDir: dir, keychain: false, listener: NullListener())
    let lib = await openLibrary(dir)
    #expect(lib.phase == .vaultInUse)
    _ = holder
}

@MainActor @Test func externalChangeRefreshesTheList() async throws {
    let lib = await openLibrary()
    let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    _ = try await lib.run { try $0.setTitle(id: id, title: "from an agent") }
    lib.listener.noteChanged(id: id, source: .agent)
    for _ in 0..<50 where b.openNote?.meta.title != "from an agent" { try await Task.sleep(for: .milliseconds(20)) }
    #expect(b.visibleNotes.first?.meta.title == "from an agent")
    #expect(b.openNote?.meta.title == "from an agent")
}

@MainActor @Test func deleteNotebookMovesItsNotesToTrash() async throws {
    let lib = await openLibrary()
    let b = Browser(library: lib)
    await lib.createNotebook(name: "Work", parent: nil)
    let work = try #require(lib.notebooks.first?.id)
    await lib.createNotebook(name: "waymark", parent: work)
    let sub = try #require(lib.notebooks.first?.children.first?.id)
    await b.select(.notebook(sub)); await b.createNote(); await b.createNote()
    await b.select(.notebook(work)); await b.createNote()
    #expect(lib.count(.notebook(work)) == 3)
    await lib.deleteNotebook(id: work)
    #expect(lib.count(.trash) == 3)
    #expect(lib.count(.allNotes) == 0)
}

@MainActor @Test func firstLaunchEndsWhenNotesArrive() async throws {
    let lib = await openLibrary()
    #expect(lib.phase == .firstLaunch)
    _ = try await lib.run { try $0.createNote(notebookId: nil) }  // as an agent or sync would
    lib.listener.notesChanged()
    for _ in 0..<50 where lib.phase != .ready { try await Task.sleep(for: .milliseconds(20)) }
    #expect(lib.phase == .ready)
}

/// A call waiting on the network must not queue the editor's vault calls behind it.
@MainActor @Test func networkCallsDoNotHoldUpVaultCalls() async throws {
    let lib = await openLibrary()
    let started = DispatchSemaphore(value: 0), released = DispatchSemaphore(value: 0)
    async let slow = lib.runNetwork { _ in
        started.signal()
        return released.wait(timeout: .now() + 5) == .success
    }
    while !signalled(started) { try await Task.sleep(for: .milliseconds(10)) }
    try await lib.run { _ in _ = released.signal() }
    #expect(try await slow, "run waited for the network call to finish")
}

/// `wait` is off limits in async code; this never blocks.
private func signalled(_ s: DispatchSemaphore) -> Bool { s.wait(timeout: .now()) == .success }

@MainActor @Test func latestTextIncludesQueuedTyping() async throws {
    let lib = await openLibrary()
    let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    #expect(b.latestText(for: id) == "")
    b.type(text: "milk", in: id)   // queued, not saved yet
    #expect(b.latestText(for: id) == "milk")
    await b.flush()
    await b.selectNote(id)
    #expect(b.latestText(for: id) == "milk")
}
