import Foundation
import Testing
#if os(macOS)
import AppKit
#endif
@testable import WaymarkKit

private struct Setup {
    let lib: Library, b: Browser
    let old: String, one: String, two: String
}

@MainActor
private func addNote(_ lib: Library, _ title: String, _ text: String) async throws -> String {
    let id = try await lib.run { s in
        let id = try s.createNote(notebookId: nil).id
        _ = try s.setTitle(id: id, title: title)
        if !text.isEmpty { _ = try s.applyEdit(id: id, edits: [TextEdit(from: 0, to: 0, insert: text)], baseVersion: nil) }
        return id
    }
    await lib.refresh()
    return id
}

/// "Old", open in `b`, and two notes that link to it, "One" once and "Two" twice.
@MainActor
private func renameSetup(_ dir: URL = tempVault()) async throws -> Setup {
    let lib = await openLibrary(dir); let b = Browser(library: lib)
    let old = try await addNote(lib, "Old", "")
    let one = try await addNote(lib, "One", "see [[Old]] now")
    let two = try await addNote(lib, "Two", "[[old]] and [[Old]]")
    await b.selectNote(old)
    return Setup(lib: lib, b: b, old: old, one: one, two: two)
}

private func ask(_ id: String, _ title: String, _ notes: Int = 2) -> RenameBar {
    RenameBar(noteId: id, oldTitle: title, phase: .ask(notes: notes))
}

@MainActor
private func rename(_ b: Browser, _ id: String, to title: String) async {
    b.queueTitle(title, for: id)
    await b.titleDone(id).value
}

/// How many links the bar says were changed; nil when it says something else.
@MainActor
private func updated(_ b: Browser) -> Int? {
    guard case .done(let edits)? = b.renameBar?.phase else { return nil }
    return edits.reduce(0) { $0 + $1.undo.count }
}

/// Keeps the vault busy, as a big autosave does, until the returned `release` is called: calls
/// made meanwhile wait, in their order. One test at a time: each holds a thread of the pool all
/// tests share, and once they hold every one, none gets to its `release`.
@MainActor
private func busy(_ lib: Library) async -> () -> Void {
    while vaultHeld { try? await Task.sleep(for: .milliseconds(5)) }
    vaultHeld = true
    let gate = DispatchSemaphore(value: 0)
    Task { try await lib.run { _ in gate.wait() } }
    await turns()
    return { gate.signal(); vaultHeld = false }
}

@MainActor private var vaultHeld = false

/// What was started gets as far as it can without the vault.
@MainActor
private func turns() async { for _ in 0..<20 { await Task.yield() } }

// MARK: The question

@MainActor @Test func renameAsksOnceWhenTheTitleIsLeft() async throws {
    let s = try await renameSetup(), b = s.b
    for t in ["K", "Ke", "Key"] {
        b.queueTitle(t, for: s.old)
        await b.flush()
        #expect(b.renameBar == nil)
    }
    await b.titleDone(s.old).value
    #expect(b.renameBar == ask(s.old, "Old") && b.renameText == "2 notes link to “Old”.")
    b.dismissRename()
    #expect(b.renameBar == nil)
    await b.titleDone(s.old).value
    #expect(b.renameBar == nil)
    _ = try await addNote(s.lib, "Three", "[[Key]]")
    await rename(b, s.old, to: "Keys")
    #expect(b.renameBar == ask(s.old, "Key", 1))
}

@MainActor @Test func renameUnansweredKeepsTheFirstTitle() async throws {
    let s = try await renameSetup(), b = s.b
    for t in ["B", "C"] {
        await rename(b, s.old, to: t)
        #expect(b.renameBar == ask(s.old, "Old"))
    }
    await rename(b, s.old, to: "Old")
    #expect(b.renameBar == nil)
}

@MainActor @Test func renameWaitsForATitleALinkCanHold() async throws {
    let s = try await renameSetup(), b = s.b
    await rename(b, s.old, to: "")
    #expect(b.renameBar == nil)
    await rename(b, s.old, to: "C")
    #expect(b.renameBar == ask(s.old, "Old"))
    await rename(b, s.old, to: "C|D")
    #expect(b.renameBar == nil)
    await rename(b, s.old, to: "D")
    #expect(b.renameBar == ask(s.old, "Old"))
}

/// Emptied with the question still there: nothing can be changed yet, and "Old" isn't forgotten.
@MainActor @Test func renameUpdateWithNoTitleYetKeepsTheOldOne() async throws {
    let s = try await renameSetup(), b = s.b
    await rename(b, s.old, to: "B")
    b.queueTitle("", for: s.old)
    await b.updateLinks()
    #expect(b.renameBar == nil && s.lib.actionError == nil)
    #expect(try await body(s.lib, s.one) == "see [[Old]] now")
    await rename(b, s.old, to: "C")
    #expect(b.renameBar == ask(s.old, "Old"))
}

@MainActor @Test func renameAsksWhenAnotherNoteIsChosen() async throws {
    let s = try await renameSetup(), b = s.b
    b.queueTitle("Key", for: s.old)
    await b.selectNote(s.one)
    // Looked at as soon as it is there: it never says "now “Old”".
    let deadline = Date.now + 10
    while b.renameBar == nil, .now < deadline { await Task.yield() }
    #expect(b.renameBar == ask(s.old, "Old"))
    #expect(b.renameText == "2 notes link to “Old”, now “Key”.")
}

/// A letter that arrives for the note just left: the open note's title isn't what it had. That
/// one is a template, as the core asks nothing about a title a note still has.
@MainActor @Test func renameNeverAsksAboutAnotherNotesTitle() async throws {
    let s = try await renameSetup(), b = s.b
    _ = try await addNote(s.lib, "Three", "[[One]]")
    await b.selectNote(s.one)
    await b.setTemplate(true)
    await rename(b, s.old, to: "Older")
    #expect(b.renameBar == nil)
    #expect(try await s.lib.run { try $0.note(id: s.old).meta.title } == "Older")
}

/// The one question goes, and the title it was about: by the next rename there are links to "B".
@MainActor @Test func renameOfASecondNoteReplacesTheQuestion() async throws {
    let s = try await renameSetup(), b = s.b
    _ = try await addNote(s.lib, "Three", "[[One]]")
    await rename(b, s.old, to: "B")
    await b.selectNote(s.two)
    await rename(b, s.two, to: "Second")   // nobody links to it
    #expect(b.renameBar == ask(s.old, "Old"))
    await b.selectNote(s.one)
    await rename(b, s.one, to: "First")
    #expect(b.renameBar == ask(s.one, "One", 1))
    _ = try await addNote(s.lib, "Four", "[[B]]")
    await b.selectNote(s.old)
    await rename(b, s.old, to: "C")
    #expect(b.renameBar == ask(s.old, "B", 1))
}

@MainActor @Test func renameByAnAgentOrElsewhereAsksNothing() async throws {
    let dir = tempVault()
    let s = try await renameSetup(dir), b = s.b
    _ = try await agentCall(dir, agent: "Claude Code", tool: "update_note", args: ["id": s.old, "title": "Agent's"])
    s.lib.listener.noteChanged(id: s.old, source: .agent)
    for _ in 0..<300 where b.openNote?.meta.title != "Agent's" { try await Task.sleep(for: .milliseconds(10)) }
    #expect(b.openNote?.meta.title == "Agent's")
    await b.titleDone(s.old).value
    #expect(b.renameBar == nil)
    let other = Browser(library: s.lib)
    _ = try await addNote(s.lib, "Three", "[[Agent's]]")
    await other.selectNote(s.old)
    await rename(other, s.old, to: "Elsewhere")
    #expect(other.renameBar == ask(s.old, "Agent's", 1))
    await b.titleDone(s.old).value
    #expect(b.renameBar == nil)
}

/// Nor after an update here: that rename is over, and only what is typed here starts another.
@MainActor @Test(arguments: [OnRename.ask, .always]) func renameByAnAgentAfterAnUpdateAsksNothing(_ on: OnRename) async throws {
    let dir = tempVault()
    let s = try await renameSetup(dir), b = s.b
    await s.lib.setOnRename(on)
    for title in ["Key", "Keys"] {
        await rename(b, s.old, to: title)
        await b.updateLinks()   // with Always there is no question left
        #expect(updated(b) == 3)
        #expect(try await body(s.lib, s.one) == "see [[\(title)]] now")
    }
    let bar = b.renameBar
    _ = try await agentCall(dir, agent: "Claude Code", tool: "update_note", args: ["id": s.old, "title": "Agent's"])
    s.lib.listener.noteChanged(id: s.old, source: .agent)
    for _ in 0..<300 where b.openNote?.meta.title != "Agent's" { try await Task.sleep(for: .milliseconds(10)) }
    #expect(b.openNote?.meta.title == "Agent's")
    await b.titleDone(s.old).value
    #expect(b.renameBar == bar)
    #expect(try await body(s.lib, s.one) == "see [[Keys]] now")
}

/// Not Now while the question is being asked again: it doesn't come back.
@MainActor @Test func renameNotNowHoldsWhileTheVaultIsBusy() async throws {
    let s = try await renameSetup(), b = s.b
    await rename(b, s.old, to: "B")
    #expect(b.renameBar == ask(s.old, "Old"))
    let release = await busy(s.lib)
    let again = b.titleDone(s.old)
    await turns()
    b.dismissRename()
    release()
    await again.value
    #expect(b.renameBar == nil)
}

/// Always, and the vault is busy: a title that is still typed when its turn comes isn't in the links. A note that has
/// the half title would keep them.
@MainActor @Test func renameAlwaysWaitsForATitleThatIsTypedOn() async throws {
    let s = try await renameSetup(), b = s.b
    let plan = try await addNote(s.lib, "Plan", ""), both = try await addNote(s.lib, "Both", "see [[Old]] and [[Plan]]")
    _ = try await addNote(s.lib, "Road", "")
    await s.lib.setOnRename(.always)
    b.queueTitle("New", for: s.old)
    await b.selectNote(plan)
    var release = await busy(s.lib)
    let left = b.titleDone(s.old)
    let disappeared = Task { await b.finishRename() }   // the title field of the first note
    await turns()
    b.queueTitle("Road", for: plan)
    release()
    await left.value
    await disappeared.value
    #expect(try await body(s.lib, both) == "see [[New]] and [[Plan]]")
    // Left, and typed in again.
    release = await busy(s.lib)
    b.queueTitle("Road m", for: plan)
    let again = b.titleDone(plan)
    await turns()
    b.queueTitle("Roadma", for: plan)
    release()
    await again.value
    #expect(try await body(s.lib, both) == "see [[New]] and [[Plan]]")
    await rename(b, plan, to: "Roadmap")
    #expect(try await body(s.lib, both) == "see [[New]] and [[Roadmap]]")
    await b.undoLinks()
    #expect(try await body(s.lib, both) == "see [[New]] and [[Plan]]")
}

/// Back at the first title there is nothing to ask, but the person types on before that is known.
@MainActor @Test func renameTypedOnWhileItAsksKeepsTheOldTitle() async throws {
    let s = try await renameSetup(), b = s.b
    b.queueTitle("Olds", for: s.old)
    b.queueTitle("Old", for: s.old)
    await b.flush()
    let release = await busy(s.lib)
    let done = b.titleDone(s.old)
    await turns()
    b.queueTitle("Older", for: s.old)
    release()
    await done.value
    #expect(b.renameBar == nil)
    await b.titleDone(s.old).value
    #expect(b.renameBar == ask(s.old, "Old"))
}

/// Left, and typed in again while the vault was busy: no question in the middle of a word.
@MainActor @Test func renameAsksNothingWhileTheTitleIsTypedInAgain() async throws {
    let s = try await renameSetup(), b = s.b
    b.queueTitle("Key", for: s.old)
    let release = await busy(s.lib)
    let left = b.titleDone(s.old)
    await turns()
    b.queueTitle("Keys", for: s.old)
    release()
    await left.value
    #expect(b.renameBar == nil)
    await b.titleDone(s.old).value
    #expect(b.renameBar == ask(s.old, "Old"))
}

/// Every letter is saved before the links are looked at, however busy the vault is.
@MainActor @Test func renameLooksAtTheLastTitle() async throws {
    let s = try await renameSetup(), b = s.b
    await s.lib.setOnRename(.always)
    let release = await busy(s.lib)
    for t in ["K", "Ke", "Key"] { b.queueTitle(t, for: s.old) }
    let done = b.titleDone(s.old)
    await turns()
    release()
    await done.value
    #expect(try await body(s.lib, s.one) == "see [[Key]] now")
}

/// The same note in two windows: the second shows the new title, and a rename there counts from it.
@MainActor @Test func renameInASecondWindowCountsFromTheTitleOfTheFirst() async throws {
    let s = try await renameSetup(), b = s.b
    let other = Browser(library: s.lib)
    await other.selectNote(s.old)
    await rename(b, s.old, to: "Key")
    await b.updateLinks()
    for _ in 0..<100 where other.openNote?.meta.title != "Key" { try await Task.sleep(for: .milliseconds(20)) }
    #expect(other.openNote?.meta.title == "Key")
    await rename(other, s.old, to: "Keys")
    #expect(other.renameBar == ask(s.old, "Key"))
}

// MARK: Update Links, Undo and the setting

@MainActor @Test func renameUpdateThenUndo() async throws {
    let s = try await renameSetup(), b = s.b
    await rename(b, s.old, to: "Key")
    await b.updateLinks()
    #expect(updated(b) == 3 && b.renameText == "Updated 3 links")
    #expect(try await body(s.lib, s.one) == "see [[Key]] now")
    #expect(try await body(s.lib, s.two) == "[[Key]] and [[Key]]")
    await linksSettled(b)
    #expect(Set(b.links.linked.map(\.id)) == [s.one, s.two])
    await b.undoLinks()
    #expect(b.renameBar == nil)
    #expect(try await body(s.lib, s.one) == "see [[Old]] now")
    #expect(try await body(s.lib, s.two) == "[[old]] and [[Old]]")
    await linksSettled(b)
    #expect(b.links.linked.isEmpty)
    await b.titleDone(s.old).value
    #expect(b.renameBar == nil)
}

@MainActor @Test func renameAlwaysUpdatesAtOnce() async throws {
    let dir = tempVault()
    let s = try await renameSetup(dir), b = s.b
    #expect(s.lib.onRename == .ask)
    await s.lib.setOnRename(.always)
    #expect(s.lib.onRename == .always)
    b.queueTitle("Key", for: s.old)
    let first = b.titleDone(s.old), second = b.titleDone(s.old)
    await first.value
    await second.value
    #expect(updated(b) == 3)
    #expect(try await body(s.lib, s.one) == "see [[Key]] now")
    await b.titleDone(s.old).value
    #expect(updated(b) == 3)
    s.lib.shutdown()
    try await s.lib.reopen(options: SessionOptions(agentEndpoint: false, autoSync: false, deviceName: nil))
    #expect(s.lib.onRename == .always)
}

/// The window closes or the app quits with the cursor still in the title.
@MainActor @Test func renameEndsWithItsWindowOnlyWhenItAlwaysUpdates() async throws {
    let s = try await renameSetup(), b = s.b
    b.queueTitle("Key", for: s.old)
    await s.lib.finishRenames()
    #expect(b.renameBar == nil)
    #expect(try await body(s.lib, s.one) == "see [[Old]] now")
    await s.lib.setOnRename(.always)
    b.queueTitle("Keys", for: s.old)
    await s.lib.finishRenames()
    #expect(try await body(s.lib, s.one) == "see [[Keys]] now")
}

/// Lock Now takes the note away with the cursor in its title; then the app quits.
@MainActor @Test func renameEndsWithTheAppAlsoAfterLockNow() async throws {
    let s = try await renameSetup(), b = s.b
    _ = try await s.lib.setUpLock(password: "correct horse", hint: nil, vaultRecoveryKey: nil)
    try await s.lib.lockNote(s.old)
    await s.lib.setOnRename(.always)
    b.queueTitle("Key", for: s.old)
    await b.flush()
    await s.lib.lockNow()
    #expect(b.openNote == nil)
    await s.lib.finishRenames()
    #expect(try await body(s.lib, s.one) == "see [[Key]] now")
}

/// Pressed, and the app quits: the links are changed first.
@MainActor @Test func renameUpdateIsWaitedForBeforeQuitting() async throws {
    let s = try await renameSetup(), b = s.b
    await rename(b, s.old, to: "Key")
    let release = await busy(s.lib)
    Task { await b.updateLinks() }
    await turns()
    let quit = Task { await s.lib.finishRenames() }
    await turns()
    release()
    await quit.value
    #expect(updated(b) == 3)
}

@MainActor @Test func renameNeverAsksNothing() async throws {
    let s = try await renameSetup(), b = s.b
    await s.lib.setOnRename(.never)
    #expect(s.lib.onRename == .never)
    await rename(b, s.old, to: "Key")
    #expect(b.renameBar == nil)
    #expect(try await body(s.lib, s.one) == "see [[Old]] now")
}

@MainActor @Test func renameUndoGoesAwayByItself() async throws {
    let s = try await renameSetup(), b = s.b
    b.undoShown = .milliseconds(50)
    await rename(b, s.old, to: "Key")
    try await Task.sleep(for: .milliseconds(200))
    #expect(b.renameBar == ask(s.old, "Old"))   // the question stays
    await b.updateLinks()
    for _ in 0..<300 where b.renameBar != nil { try await Task.sleep(for: .milliseconds(10)) }
    #expect(b.renameBar == nil)
    #expect(try await body(s.lib, s.one) == "see [[Key]] now")
}

#if os(macOS)
/// The bar moves the lines: it leaves time for the second press of a double click. Only what shows waits.
@MainActor @Test func renameBarWaitsForASecondPress() async throws {
    let s = try await renameSetup(), b = s.b
    b.textPressed()
    await rename(b, s.old, to: "Key")
    #expect(b.renameBar == ask(s.old, "Old") && b.shownBar == nil && b.renameText == nil)
    b.queueTitle("Keys", for: s.old)   // typed meanwhile: the question isn't lost
    b.textPressed()
    for _ in 0..<500 where b.shownBar == nil { try await Task.sleep(for: .milliseconds(10)) }
    #expect(b.shownBar == ask(s.old, "Old"))
    b.textPressed()
    b.dismissRename()
    #expect(b.renameBar == nil && b.shownBar != nil)
    for _ in 0..<500 where b.shownBar != nil { try await Task.sleep(for: .milliseconds(10)) }
    #expect(b.shownBar == nil)
}

/// Two notes renamed, the second just now: a press on the question about the first isn't an answer about the second.
@MainActor @Test func renameButtonsAnswerOnlyWhatShows() async throws {
    let s = try await renameSetup(), b = s.b
    let both = try await addNote(s.lib, "Both", "[[Old]] and [[One]]")
    await rename(b, s.old, to: "Key")
    #expect(b.shownBar == ask(s.old, "Old", 3))
    await b.selectNote(s.one)
    b.textPressed()
    await rename(b, s.one, to: "Next")
    #expect(b.renameBar == ask(s.one, "One", 1) && b.shownBar == ask(s.old, "Old", 3))
    await b.updateLinks()
    b.dismissRename()
    #expect(b.renameBar == ask(s.one, "One", 1))
    #expect(try await body(s.lib, both) == "[[Old]] and [[One]]")
    for _ in 0..<500 where b.shownBar != b.renameBar { try await Task.sleep(for: .milliseconds(10)) }
    // Pressed before the bar changed, and run after it.
    await b.updateLinks(ask(s.old, "Old", 3))
    b.dismissRename(ask(s.old, "Old", 3))
    #expect(b.renameBar == ask(s.one, "One", 1))
    #expect(try await body(s.lib, both) == "[[Old]] and [[One]]")
    // The same note, asked about again: the press counts.
    try await s.lib.run { _ = try $0.applyEdit(id: s.two, edits: [TextEdit(from: 0, to: 0, insert: "[[One]] ")], baseVersion: nil) }
    b.textPressed()
    await b.titleDone(s.one).value
    #expect(b.renameBar == ask(s.one, "One", 2) && b.shownBar == ask(s.one, "One", 1))
    await b.updateLinks()
    #expect(try await body(s.lib, both) == "[[Old]] and [[Next]]")
}

/// Undo pressed while it shows, though its time was over before the button was up again.
@MainActor @Test func renameUndoThatStillShowsCounts() async throws {
    let s = try await renameSetup(), b = s.b
    b.undoShown = .milliseconds(500)
    await rename(b, s.old, to: "Key")
    await b.updateLinks()
    for _ in 0..<500 where b.renameBar != nil {
        b.textPressed()
        try await Task.sleep(for: .milliseconds(10))
    }
    #expect(b.renameBar == nil && b.renameText == "Updated 3 links")
    // The bar goes with the button's release, before what the button starts gets its turn.
    let pressed = try #require(b.shownBar)
    for _ in 0..<500 where b.shownBar != nil { try await Task.sleep(for: .milliseconds(10)) }
    await b.undoLinks(pressed)
    #expect(try await body(s.lib, s.one) == "see [[Old]] now")
}
#endif

@MainActor @Test func renameKeepsTypingInAnotherWindow() async throws {
    let s = try await renameSetup(), b = s.b
    let other = Browser(library: s.lib)
    await other.selectNote(s.one)
    await rename(b, s.old, to: "Key")
    var editor = "see [[Old]] now"
    for letter in " and [[Old]]" {
        editor.append(letter)
        other.type(text: editor, in: s.one)
    }
    await b.updateLinks()
    #expect(try await body(s.lib, s.one) == "see [[Key]] now and [[Key]]")
    try await settle(other, &editor)
    #expect(editor == "see [[Key]] now and [[Key]]")
    editor = "Do " + editor
    other.type(text: editor, in: s.one)
    editor += ", always"
    other.type(text: editor, in: s.one)
    await b.undoLinks()
    #expect(try await body(s.lib, s.one) == "Do see [[Old]] now and [[Old]], always")
    try await settle(other, &editor)
    #expect(editor == "Do see [[Old]] now and [[Old]], always")
}

/// Typed after the update asked for the notes, before the window has their new text: it gets
/// that without another letter being typed.
@MainActor @Test func renameKeepsTypingDuringTheUpdate() async throws {
    let s = try await renameSetup(), b = s.b
    let other = Browser(library: s.lib)
    await other.selectNote(s.one)
    await rename(b, s.old, to: "Key")
    let release = await busy(s.lib)
    let update = Task { await b.updateLinks() }
    await turns()
    var editor = "see [[Old]] now and then"
    other.type(text: editor, in: s.one)
    release()
    await update.value
    await other.flush()
    #expect(try await body(s.lib, s.one) == "see [[Key]] now and then")
    try await settle(other, &editor)
    #expect(editor == "see [[Key]] now and then")
    editor += "!"
    await other.edit(text: editor, in: s.one)
    #expect(try await body(s.lib, s.one) == editor)
}

/// The editor in the other window declines a text offered while it was being typed in. By then
/// that typing can be saved: no save is left to offer the text again.
@MainActor @Test func renameTextIsOfferedAgainOnceTheTypingIsSaved() async throws {
    let s = try await renameSetup(), b = s.b
    let other = Browser(library: s.lib)
    await other.selectNote(s.one)
    await rename(b, s.old, to: "New")
    await b.updateLinks()
    let offer = try #require(other.pendingReload)
    await other.edit(text: "see [[Old]] now too", in: s.one)
    other.declineReload(offer)
    for _ in 0..<100 where other.pendingReload == nil { try await Task.sleep(for: .milliseconds(20)) }
    let again = try #require(other.pendingReload)
    #expect(again.from == "see [[Old]] now too" && again.text == "see [[New]] now too")
    #expect(other.acceptReload(again))
}

/// Undone before the editor could take it, as during a press of the mouse: the text of before is what the vault has.
@MainActor @Test func aChangeTakenBackWhileItIsOfferedIsNotTaken() async throws {
    let s = try await renameSetup()
    let other = Browser(library: s.lib)
    await other.selectNote(s.one)
    let before = try #require(other.openNote?.body)
    for text in ["AGENT ", ""] {
        let edit = TextEdit(from: 0, to: text.isEmpty ? 6 : 0, insert: text)
        try await s.lib.run { _ = try $0.applyEdit(id: s.one, edits: [edit], baseVersion: nil) }
        await other.externalChange(s.one)
        #expect(other.pendingReload?.text == (text.isEmpty ? nil : text + before))
    }
}

/// While the window reads the note for one change, the next one lands: it is looked at again.
@MainActor @Test func aChangeThatLandsDuringTheReadIsOffered() async throws {
    let s = try await renameSetup()
    let other = Browser(library: s.lib)
    await other.selectNote(s.one)
    let text = "see [[Old]] now too"
    await other.edit(text: text, in: s.one)
    let release = await busy(s.lib)
    let read = Task { await other.offerReload(s.one) }
    await turns()
    let landed = Task { try await s.lib.run { _ = try $0.applyEdit(id: s.one, edits: [TextEdit(from: 0, to: 0, insert: "AGENT ")], baseVersion: nil) } }
    await turns()
    // The review of the note is read behind this.
    let gate = DispatchSemaphore(value: 0), held = Task { try await s.lib.run { _ in gate.wait() } }
    await turns()
    release()
    try await landed.value
    await other.externalChange(s.one)
    gate.signal()
    try await held.value
    await read.value
    for _ in 0..<100 where other.pendingReload == nil { try await Task.sleep(for: .milliseconds(20)) }
    #expect(other.pendingReload?.text == "AGENT " + text)
}

@MainActor @Test func renameTypedOnDuringAnUpdateCountsFromTheNewTitle() async throws {
    let s = try await renameSetup(), b = s.b
    await rename(b, s.old, to: "B")
    let release = await busy(s.lib)
    let update = Task { await b.updateLinks() }
    await turns()
    #expect(b.renameBar?.phase == .updating(notes: 2))
    b.queueTitle("BC", for: s.old)
    release()
    await update.value
    #expect(try await body(s.lib, s.one) == "see [[B]] now")
    await b.titleDone(s.old).value
    #expect(b.renameBar == ask(s.old, "B"))
    await b.updateLinks()
    #expect(try await body(s.lib, s.one) == "see [[BC]] now")
    #expect(try await body(s.lib, s.two) == "[[BC]] and [[BC]]")
}

/// Its answer is on the way: an older look at the links doesn't bring the buttons back.
@MainActor @Test func renameUpdateIsPressedOnce() async throws {
    let s = try await renameSetup(), b = s.b
    await rename(b, s.old, to: "B")
    let release = await busy(s.lib)
    let again = b.titleDone(s.old)
    let update = Task { await b.updateLinks() }
    await turns()
    release()
    await again.value
    #expect(b.renameBar?.phase == .updating(notes: 2))
    await b.updateLinks()   // a second press
    await update.value
    #expect(updated(b) == 3)
}

/// The links were fixed by hand meanwhile: there is nothing to say.
@MainActor @Test func renameUpdateThatChangesNothingTakesTheQuestionAway() async throws {
    let s = try await renameSetup(), b = s.b
    await rename(b, s.old, to: "Key")
    #expect(b.renameBar == ask(s.old, "Old"))
    try await s.lib.run { v in
        for id in [s.one, s.two] {
            let n = try v.note(id: id)
            _ = try v.applyEdit(id: id, edits: [TextEdit(from: 0, to: UInt32(n.body.utf16.count), insert: "")], baseVersion: nil)
        }
    }
    await b.updateLinks()
    #expect(b.renameBar == nil && s.lib.actionError == nil)
}

// MARK: Failures

@MainActor @Test func renameUpdateThatFailsIsSaidAndTheQuestionStays() async throws {
    let dir = tempVault()
    let s = try await renameSetup(dir), b = s.b
    await rename(b, s.old, to: "Key")
    // The vault can't be opened again, so every call fails.
    try FileManager.default.removeItem(at: dir)
    try Data().write(to: dir)
    _ = try? await s.lib.reopen(options: SessionOptions(agentEndpoint: false, autoSync: false, deviceName: nil))
    await b.updateLinks()
    #expect(s.lib.actionError == "The vault isn't open." && b.renameBar == ask(s.old, "Old"))
    // An error isn't "wait": it is said, and the question stays.
    s.lib.actionError = nil
    await b.titleDone(s.old).value
    #expect(s.lib.actionError == "The vault isn't open." && b.renameBar == ask(s.old, "Old"))
    // But once: a title that can't be saved says it already.
    s.lib.actionError = nil
    b.queueTitle("Keys", for: s.old)
    await b.flush()
    #expect(s.lib.actionError == "The vault isn't open.")
    s.lib.actionError = nil
    await b.titleDone(s.old).value
    #expect(s.lib.actionError == nil)
}

/// None of the linking notes can be read: that is said, and the old title still counts.
@MainActor @Test func renameUpdateThatCanChangeNoNoteIsSaid() async throws {
    let dir = tempVault()
    let s = try await renameSetup(dir), b = s.b
    await rename(b, s.old, to: "Key")
    s.lib.shutdown()
    for id in [s.one, s.two] {
        let files = try FileManager.default.subpathsOfDirectory(atPath: dir.path).filter { $0.contains(id) }
        #expect(!files.isEmpty)
        for f in files { try Data("damaged".utf8).write(to: dir.appending(path: f)) }
    }
    try await s.lib.reopen(options: SessionOptions(agentEndpoint: false, autoSync: false, deviceName: nil))
    await b.updateLinks()
    #expect(s.lib.actionError == "The notes that link to it can't be changed." && b.renameBar == ask(s.old, "Old"))
}

@MainActor @Test func renameOfANoteDeletedElsewhereAsksAndSaysNothing() async throws {
    let s = try await renameSetup(), b = s.b
    b.queueTitle("Key", for: s.old)
    await b.flush()
    try await s.lib.run { _ = try $0.trashNote(id: s.old); _ = try $0.emptyTrash() }
    await b.titleDone(s.old).value
    #expect(b.renameBar == nil && s.lib.actionError == nil)
}

@MainActor @Test func renameQuestionGoesWithItsNote() async throws {
    let s = try await renameSetup(), b = s.b
    await rename(b, s.old, to: "Key")
    #expect(b.renameBar == ask(s.old, "Old"))
    try await s.lib.run { _ = try $0.trashNote(id: s.old); _ = try $0.emptyTrash() }
    await s.lib.refresh()
    await b.flush()
    #expect(b.renameBar == nil && s.lib.actionError == nil)
}

/// Deleted, but the lists don't know yet: Update Links says so once, and the question goes.
@MainActor @Test func renameUpdateForADeletedNoteIsSaidOnce() async throws {
    let s = try await renameSetup(), b = s.b
    await rename(b, s.old, to: "Key")
    try await s.lib.run { _ = try $0.trashNote(id: s.old); _ = try $0.emptyTrash() }
    await b.updateLinks()
    #expect(b.renameBar == nil && s.lib.actionError == "That note is no longer here.")
    s.lib.actionError = nil
    await s.lib.refresh()
    await b.titleDone(s.old).value
    #expect(b.renameBar == nil && s.lib.actionError == nil)
}

// MARK: Copy

@Test func renameLineCopy() {
    func line(_ phase: RenameBar.Phase, open: String? = "a", locked: Bool = false) -> String {
        renameLine(RenameBar(noteId: "a", oldTitle: "Old", phase: phase), open: open, newTitle: "New", lockedNotes: locked)
    }
    func edit(_ links: Int) -> LinkEdit {
        LinkEdit(id: "b", title: "New", version: "", undo: Array(repeating: TextEdit(from: 0, to: 3, insert: "Old"), count: links))
    }
    #expect(line(.ask(notes: 1)) == "1 note links to “Old”.")
    #expect(line(.ask(notes: 3)) == "3 notes link to “Old”.")
    #expect(line(.ask(notes: 3), open: "b") == "3 notes link to “Old”, now “New”.")
    #expect(renameLine(ask("a", "Old"), open: "b", newTitle: "", lockedNotes: false) == "2 notes link to “Old”.")   // deleted a moment ago
    #expect(line(.ask(notes: 1), open: nil) == "1 note links to “Old”, now “New”.")
    #expect(line(.ask(notes: 3), locked: true) == "3 notes link to “Old”. Locked notes aren't checked.")
    #expect(line(.ask(notes: 3), open: "b", locked: true) == "3 notes link to “Old”, now “New”. Locked notes aren't checked.")
    #expect(line(.updating(notes: 3)) == "3 notes link to “Old”.")
    #expect(line(.done([edit(1)]), open: "b", locked: true) == "Updated 1 link")
    #expect(line(.done([edit(1), edit(2)])) == "Updated 3 links")
}

@MainActor @Test func renameSaysLockedNotesArentChecked() async throws {
    let s = try await renameSetup(), b = s.b
    _ = try await s.lib.setUpLock(password: "correct horse", hint: nil, vaultRecoveryKey: nil)
    let secret = try await addNote(s.lib, "Secret", "[[Old]]")
    try await s.lib.lockNote(secret)
    await rename(b, s.old, to: "Key")
    #expect(b.renameText == "2 notes link to “Old”. Locked notes aren't checked.")
    try await s.lib.run { _ = try $0.trashNote(id: secret) }
    await s.lib.refresh()
    #expect(b.renameText == "2 notes link to “Old”.")
}

#if os(macOS)
/// A word still being composed (Telex) never reaches the title's binding when another note is
/// chosen by a menu key or the app quits. What it shows is saved, and is what the question names.
@MainActor @Test func renameSavesAWordStillBeingComposed() async throws {
    let s = try await renameSetup(), b = s.b
    let title = NSTextField(frame: NSRect(x: 0, y: 0, width: 200, height: 30))
    title.placeholderString = titlePlaceholder
    let window = NSWindow(contentRect: title.frame, styleMask: [.titled], backing: .buffered, defer: true)
    window.contentView = title
    #expect(window.makeFirstResponder(title))
    let editor = try #require(title.currentEditor() as? NSTextView)
    let place = NSRange(location: NSNotFound, length: 0)
    let watch = NotificationCenter.default.addObserver(forName: NSText.didChangeNotification, object: editor, queue: nil) { n in
        nonisolated(unsafe) let n = n
        MainActor.assumeIsolated {
            if let text = titleFieldText(after: n, in: editor, undone: false) { b.queueTitle(text, for: s.old) }
        }
    }
    defer { NotificationCenter.default.removeObserver(watch) }
    for form in ["k", "kh", "kho", "khô", "không"] {
        editor.setMarkedText(form, selectedRange: NSRange(location: form.utf16.count, length: 0), replacementRange: place)
        // SwiftUI's field says so for each form; a plain one only for the word committed.
        NotificationCenter.default.post(name: NSText.didChangeNotification, object: editor)
    }
    #expect(editor.hasMarkedText())
    await b.selectNote(s.one)
    await b.titleDone(s.old).value
    #expect(b.renameBar == ask(s.old, "Old") && b.renameText == "2 notes link to “Old”, now “không”.")
    // Committed: the binding has it now.
    editor.insertText("không", replacementRange: place)
    #expect(titleFieldText(after: Notification(name: NSText.didChangeNotification, object: editor), in: editor, undone: false) == nil)
}
#endif
