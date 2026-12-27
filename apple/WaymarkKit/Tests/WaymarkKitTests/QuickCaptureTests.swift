#if os(macOS)
import AppKit
#endif
import Foundation
import os
import Testing
@testable import WaymarkKit

/// Preferences of its own for each test, in memory: a named suite leaves its file in the person's
/// ~/Library/Preferences, even after `removePersistentDomain`.
func suite() -> UserDefaults { MemoryDefaults() }

private final class MemoryDefaults: UserDefaults, @unchecked Sendable {
    private let values = OSAllocatedUnfairLock<[String: Any]>(uncheckedState: [:])
    // `bool`, `string` and the others ask these.
    override func object(forKey key: String) -> Any? { values.withLockUnchecked { $0[key] } }
    override func set(_ value: Any?, forKey key: String) { values.withLockUnchecked { $0[key] = value } }
    override func removeObject(forKey key: String) { set(nil, forKey: key) }
}

@MainActor @Test func draftSurvivesARelaunch() {
    let d = suite()
    let q = QuickCapture(defaults: d)
    q.title = "Idea"; q.body = "call Dana"; q.tags = ["inbox"]
    let again = QuickCapture(defaults: d)
    #expect(again.title == "Idea" && again.body == "call Dana" && again.tags == ["inbox"])
}

@MainActor @Test func savingCreatesTheNoteAndClearsTheDraft() async throws {
    let d = suite(); let lib = await openLibrary()
    let book = try await lib.run { try $0.createNotebook(name: "Work", parent: nil) }
    await lib.refresh()
    let q = QuickCapture(defaults: d)
    q.title = "Idea"; q.body = "👋 body"; q.tags = ["a"]; q.notebookId = book
    let id = try #require(try await q.save(to: lib))
    let n = try await lib.run { try $0.note(id: id) }
    #expect(n.meta.title == "Idea" && n.body == "👋 body" && n.meta.tags == ["a"] && n.meta.notebookId == book)
    #expect(q.isEmpty && QuickCapture(defaults: d).isEmpty)
    #expect(QuickCapture(defaults: d).notebookId == book)
}

@MainActor @Test func anEmptyDraftSavesNothing() async throws {
    let lib = await openLibrary()
    #expect(try await QuickCapture(defaults: suite()).save(to: lib) == nil)
    #expect(lib.allNotes.isEmpty)
}

@MainActor @Test func aDeletedNotebookFallsBackToInbox() async throws {
    let lib = await openLibrary()
    let q = QuickCapture(defaults: suite())
    q.body = "x"; q.notebookId = "gone"
    let id = try #require(try await q.save(to: lib))
    #expect(try await lib.run { try $0.note(id: id) }.meta.notebookId == nil)
}

@MainActor @Test func aVaultThatIsNotOpenKeepsTheDraft() async {
    let q = QuickCapture(defaults: suite())
    q.body = "keep me"
    await #expect(throws: (any Error).self) { try await q.save(to: Library(defaults: suite())) }
    #expect(q.body == "keep me")
}

@MainActor @Test func discardThrowsTheDraftAway() {
    let d = suite(); let q = QuickCapture(defaults: d)
    q.body = "x"; q.discard()
    #expect(QuickCapture(defaults: d).isEmpty)
}

#if os(macOS)
@Test func shortcutDisplayAndStorage() {
    #expect(KeyCombo.quickCaptureDefault.display == "⌃⌥Space")
    let d = suite()
    #expect(KeyCombo.load(d) == .quickCaptureDefault)
    let k = KeyCombo(keyCode: 40, modifiers: NSEvent.ModifierFlags([.command, .shift]).rawValue)
    k.save(d)
    #expect(KeyCombo.load(d) == k && k.display == "⇧⌘K")
}

#endif

@MainActor @Test func recentNotesAreTheNewestThree() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    for t in ["a", "b", "c", "d"] { await b.createNote(); await b.setTitle(t); try await Task.sleep(for: .milliseconds(5)) }
    await lib.refresh()
    #expect(lib.recentNotes(3).map(\.meta.title) == ["d", "c", "b"])
}
