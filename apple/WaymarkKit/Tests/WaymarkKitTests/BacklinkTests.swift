import Foundation
import Testing
@testable import WaymarkKit

/// Waits for the links the window last asked for. It asks for nothing itself.
@MainActor
func linksSettled(_ b: Browser) async { await b.linksTask?.value }

/// Waits up to 10 s for a state another task brings about: a busy Mac can take seconds.
@MainActor
func eventually(_ done: () -> Bool, _ location: SourceLocation = #_sourceLocation) async throws {
    let end = ContinuousClock.now + .seconds(10)
    while !done(), ContinuousClock.now < end { try await Task.sleep(for: .milliseconds(10)) }
    #expect(done(), sourceLocation: location)
}

/// `linkSetup` made in the core: no window typed, so no list refresh is still to come.
@MainActor
private func quietSetup() async throws -> (Library, Browser, String, String) {
    let lib = await openLibrary(); let b = Browser(library: lib)
    let (other, beta) = try await lib.run { s in
        let other = try s.createNote(notebookId: nil).id, beta = try s.createNote(notebookId: nil).id
        _ = try s.applyEdit(id: other, edits: [TextEdit(from: 0, to: 0, insert: "[[Beta]]")], baseVersion: nil)
        _ = try s.setTitle(id: beta, title: "Beta")
        return (other, beta)
    }
    await lib.refresh()
    await b.selectNote(beta)
    await linksSettled(b)
    #expect(b.links.linked.map(\.id) == [other])
    return (lib, b, other, beta)
}

/// "Beta", open in `b`, and another note saying `text`.
@MainActor
private func linkSetup(_ text: String) async throws -> (Library, Browser, String, String) {
    let lib = await openLibrary(); let b = Browser(library: lib)
    await b.createNote(); let other = try #require(b.selectedNoteId)
    await b.setTitle("Alpha"); await b.edit(text: text)
    await b.createNote(); let beta = try #require(b.selectedNoteId)
    await b.setTitle("Beta")
    await lib.refresh()
    await linksSettled(b)
    return (lib, b, other, beta)
}

@MainActor @Test func backlinksOpenNoteShowsWhoLinksHere() async throws {
    let (_, b, other, beta) = try await linkSetup("see [[Beta]] now")
    await b.selectNote(beta)
    await linksSettled(b)
    let l = try #require(b.links.linked.first)
    #expect(l.id == other && l.before == "see " && l.hit == "Beta" && l.after == " now")
    #expect(b.links.mentions.isEmpty && !b.links.isEmpty && b.backlinksOpen)
}

@MainActor @Test func backlinksLinkButtonMovesTheMention() async throws {
    let (lib, b, other, _) = try await linkSetup("ask Beta today")
    #expect(b.links.mentions.map(\.id) == [other] && b.links.linked.isEmpty)
    let a = Browser(library: lib)
    await a.selectNote(other)
    var editor = "ask Beta today"
    await b.link(mentionIn: other)
    #expect(b.links.mentions.isEmpty && b.links.linked.map(\.id) == [other])
    #expect(try await body(lib, other) == "ask [[Beta]] today")
    try await settle(a, &editor)
    #expect(editor == "ask [[Beta]] today")
}

@MainActor @Test func backlinksFollowAnEditInAnotherWindow() async throws {
    let (lib, b, other, _) = try await linkSetup("nothing")
    #expect(b.links.isEmpty)
    let a = Browser(library: lib)
    await a.selectNote(other)
    await a.edit(text: "now [[Beta]]")
    await lib.refresh()
    await linksSettled(b)
    #expect(b.links.linked.map(\.id) == [other])
}

@MainActor @Test func backlinksAreNotAskedForTypingInTheOpenNote() async throws {
    let (lib, b, other, _) = try await linkSetup("[[Beta]]")
    let asked = b.linkLoads
    for text in ["x", "xy", "xyz"] {
        await b.edit(text: text)
        await lib.refresh()
        await linksSettled(b)
    }
    #expect(b.linkLoads == asked)
    let a = Browser(library: lib)
    await a.selectNote(other)
    await a.edit(text: "[[Beta]] again")
    await lib.refresh()
    await linksSettled(b)
    #expect(b.linkLoads == asked + 1 && b.links.linked.first?.after == " again")
    await b.setTitle("Gamma")
    await lib.refresh()
    await linksSettled(b)
    #expect(b.linkLoads == asked + 2 && b.links.isEmpty)
}

@MainActor @Test func backlinksRunOneMoreLoadAtMost() async throws {
    let (_, b, _, _) = try await linkSetup("[[Beta]]")
    let asked = b.linkLoads
    let first = b.reloadLinks()
    try await eventually { b.linkLoads > asked }   // under way
    for _ in 0..<5 { b.reloadLinks() }
    await first.value
    await linksSettled(b)
    #expect(b.linkLoads - asked <= 2 && b.links.linked.count == 1)
}

@MainActor @Test func backlinksClearWhenAnotherNoteIsChosen() async throws {
    let (_, b, other, beta) = try await linkSetup("[[Beta]]")
    #expect(!b.links.isEmpty)
    await b.selectNote(other)
    #expect(b.links.isEmpty)
    // An answer for the note left behind is dropped.
    await b.selectNote(beta)
    await b.selectNote(other)
    await linksSettled(b)
    #expect(b.links.isEmpty)
}

@MainActor @Test func backlinksDropANoteThatIsLocked() async throws {
    let (lib, b, other, _) = try await linkSetup("secret [[Beta]]")
    _ = try await lib.setUpLock(password: "correct horse", hint: nil, vaultRecoveryKey: nil)
    let a = Browser(library: lib)
    await a.selectNote(other)
    #expect(!b.links.isEmpty)
    let late = b.reloadLinks()
    await a.lockSelectedNote()
    // At once, with the keys still held: no wait for another load.
    #expect(b.links.isEmpty)
    await late.value
    await linksSettled(b)
    #expect(b.links.isEmpty)
}

@MainActor @Test func backlinksOfALockedNoteGoWithLockNow() async throws {
    let (lib, b, _, beta) = try await linkSetup("[[Beta]]")
    _ = try await lib.setUpLock(password: "correct horse", hint: nil, vaultRecoveryKey: nil)
    try await lib.lockNote(beta)
    await linksSettled(b)
    #expect(!b.links.isEmpty)   // unlocked: its text shows, and so do its links
    await lib.lockNow()
    #expect(b.links.isEmpty)
    await linksSettled(b)
    await b.reloadLinks().value
    #expect(b.links.isEmpty)
}

@MainActor @Test func backlinksAreAskedOnceWhenGoingThroughAList() async throws {
    let (_, b, other, beta) = try await linkSetup("[[Beta]]")
    var ids = [other]
    for _ in 0..<4 { await b.createNote(); ids.append(try #require(b.selectedNoteId)) }
    await linksSettled(b)
    let asked = b.linkLoads
    var slowest = Duration.zero
    for id in ids.dropFirst() + [beta] {
        slowest = max(slowest, await ContinuousClock().measure {
            await b.selectNote(id)
            try? await Task.sleep(for: .milliseconds(1))   // lets a load start between two keys
        })
    }
    await linksSettled(b)
    // A step slower than the delay is not going through a list.
    if slowest < .milliseconds(250) { #expect(b.linkLoads == asked + 1) }
    #expect(b.links.linked.map(\.id) == [other])
}

@MainActor @Test func backlinksLinkPressedTwiceLinksOnce() async throws {
    let (lib, b, other, _) = try await linkSetup("Beta first, then Beta second")
    async let one: Void = b.link(mentionIn: other)
    async let two: Void = b.link(mentionIn: other)
    _ = await (one, two)
    await b.link(mentionIn: other)
    #expect(try await body(lib, other) == "[[Beta]] first, then Beta second")
    #expect(b.links.mentions.isEmpty && b.links.linked.map(\.id) == [other])
}

@MainActor @Test func backlinksStayWhenTheCoreFailsAndAreAskedAgain() async throws {
    let (lib, b, other, beta) = try await quietSetup()
    // Gone from the core, but the window's lists don't know yet: the question fails.
    try await lib.run { _ = try $0.trashNote(id: beta); _ = try $0.emptyTrash() }
    await b.reloadLinks().value
    #expect(b.links.linked.map(\.id) == [other])
    let asked = b.linkLoads
    b.libraryRefreshed(justLocked: [])   // the same lists: only the failure asks again
    await linksSettled(b)
    #expect(b.linkLoads == asked + 1)
}

@MainActor @Test func backlinksAreAskedAgainAfterAChangeThatKeepsTheEditTime() async throws {
    let (lib, b, other, beta) = try await quietSetup()
    var asked = b.linkLoads
    lib.listener.noteChanged(id: other, source: .sync)
    try await eventually { b.linkLoads > asked }
    await linksSettled(b)
    #expect(b.linkLoads == asked + 1)
    asked = b.linkLoads
    lib.listener.notesChanged()
    try await eventually { b.linkLoads > asked }
    await linksSettled(b)
    #expect(b.linkLoads == asked + 1)
    // The open note's own text asks nothing. Its reload offer shows the event was handled.
    asked = b.linkLoads
    try await lib.run { _ = try $0.applyEdit(id: beta, edits: [TextEdit(from: 0, to: 0, insert: "x")], baseVersion: nil) }
    lib.listener.noteChanged(id: beta, source: .agent)
    try await eventually { b.pendingReload != nil }
    await linksSettled(b)
    #expect(b.linkLoads == asked)
}

@Test func backlinksTitlesCount() {
    #expect(linkedTitle(1) == "Linked from 1 note")
    #expect(linkedTitle(3) == "Linked from 3 notes")
    #expect(mentionsTitle(1) == "Mentioned without a link · 1")
    #expect(mentionsTitle(3) == "Mentioned without a link · 3")
    #expect(mentionsTitle(200) == "Mentioned without a link · 200+")
    #expect(mentionsMax == 200 && linksShown == 20)
}
