import Foundation
import Testing
@testable import WaymarkKit

/// Waits for the links the window last asked for. It asks for nothing itself.
@MainActor
func linksSettled(_ b: Browser) async { await b.linksTask?.value }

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
    await Task.yield()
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

@Test func backlinksTitlesCount() {
    #expect(linkedTitle(1) == "Linked from 1 note")
    #expect(linkedTitle(3) == "Linked from 3 notes")
    #expect(mentionsTitle(1) == "Mentioned without a link · 1")
    #expect(mentionsTitle(3) == "Mentioned without a link · 3")
    #expect(mentionsTitle(200) == "Mentioned without a link · 200+")
    #expect(mentionsMax == 200 && linksShown == 20)
}
