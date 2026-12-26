import Foundation
import Testing
@testable import WaymarkKit

/// A note saying `text`, and the token of that version.
@MainActor
private func historySetup(_ text: String = "old", dir: URL = tempVault()) async throws -> (Library, Browser, String, String) {
    let lib = await openLibrary(dir); let b = Browser(library: lib)
    await b.createNote(); let id = try #require(b.selectedNoteId)
    await b.edit(text: text)
    let token = try await lib.run { try $0.history(id: id, before: nil)[0].version }
    return (lib, b, id, token)
}

@MainActor
private func history(_ b: Browser) async throws -> HistoryModel {
    b.showHistory()
    let h = try #require(b.history)
    await h.load()
    return h
}

private func version(_ token: String, at: Int64?, device: String? = nil, agent: String? = nil,
                     source: String? = nil, added: UInt32 = 0, removed: UInt32 = 0) -> NoteVersion {
    NoteVersion(version: token, at: at, device: device, agent: agent, import: source, added: added, removed: removed)
}

@MainActor @Test func historyRestoreKeepsTypingThatWasNotSavedYet() async throws {
    let (lib, b, id, old) = try await historySetup()
    _ = try await history(b)
    var editor = "typed"
    b.type(text: editor, in: id)
    await b.restoreVersion(old)
    #expect(b.history == nil)
    try await settle(b, &editor)
    #expect(editor == "old" && b.pendingReload == nil)
    let second = try await lib.run { s in try s.versionText(id: id, version: s.history(id: id, before: nil)[1].version) }
    #expect(second == "typed")
}

@MainActor @Test func historyReloadsOtherWindowsAfterARestore() async throws {
    let (lib, a, id, old) = try await historySetup()
    await a.edit(text: "new")
    let b = Browser(library: lib)
    await b.selectNote(id)
    var other = "new"
    await a.restoreVersion(old)
    try await settle(b, &other)
    #expect(other == "old")
}

/// The agent bar would list lines that are gone, and refuse to undo them.
@MainActor @Test func historyRestoreAcceptsTheAgentsEdit() async throws {
    let (lib, b, id, shown) = try await agentSetup()
    var editor = shown
    #expect(b.agentReview != nil)
    // The version before the agent's.
    let old = try await lib.run { try $0.history(id: id, before: nil)[1].version }
    await b.restoreVersion(old)
    #expect(b.agentReview == nil)
    try await settle(b, &editor)
    #expect(editor == "a\nb\nc")
    #expect(try await lib.run { try $0.agentReview(id) } == nil)
}

@MainActor @Test func historyLoadSendsQueuedTypingFirst() async throws {
    let (_, b, id, _) = try await historySetup()
    b.showHistory()
    b.type(text: "queued", in: id)
    let h = try #require(b.history)
    await h.load()
    #expect(h.text == "queued" && h.error == nil)
}

@MainActor @Test func historyKeepsTheChosenVersionWhenAnAgentEdits() async throws {
    let dir = tempVault()
    let (lib, b, id, old) = try await historySetup("a\nb\nc", dir: dir)
    let h = try await history(b)
    #expect(h.versions.count == 1 && h.chosen?.version == old)
    _ = try await agentCall(dir, agent: "Claude Code", tool: "update_note", args: ["id": id, "body": "a\nB\nc"])
    await lib.refresh()
    await h.load()
    #expect(h.versions.count == 2 && h.versions.first?.agent == "Claude Code")
    #expect(h.chosen?.version == old && h.text == "a\nb\nc" && h.canRestore)
    #expect(h.lines == [DiffLine(kind: .same, text: "a"), DiffLine(kind: .removed, text: "b"),
                        DiffLine(kind: .added, text: "B"), DiffLine(kind: .same, text: "c")])
}

@MainActor @Test func historyFollowsAnOpenNoteOnRefresh() async throws {
    let (lib, b, id, _) = try await historySetup()
    let h = try await history(b)
    let a = Browser(library: lib)
    await a.selectNote(id)
    await a.edit(text: "old\nmore")
    await lib.refresh()
    try await eventually { h.text == "old\nmore" }
}

/// Each load restarts the lock's idle time, so other notes' changes must not cause one.
@MainActor @Test func historyIsAskedOnlyWhenItsNoteChanged() async throws {
    let (lib, b, id, _) = try await historySetup()
    await lib.refresh()   // the lists have the setup's edit before the history opens
    let h = try await history(b)
    let a = Browser(library: lib)
    await a.createNote(); let other = try #require(a.selectedNoteId)
    var asked = h.loads
    /// No load: `showOlder` (nothing older here) returns after any load queued before it.
    func none() async {
        await h.showOlder()
        #expect(h.loads == asked)
    }
    func one() async throws {
        try await eventually { h.loads > asked }
        await h.showOlder()
        #expect(h.loads == asked + 1)
        asked = h.loads
    }
    await a.edit(text: "elsewhere")
    await lib.refresh()
    await none()
    // A new title in the lists shows the event was handled.
    try await lib.run { _ = try $0.setTitle(id: other, title: "Agent's") }
    lib.listener.noteChanged(id: other, source: .agent)
    try await eventually { lib.allNotes.contains { $0.meta.title == "Agent's" } }
    await none()
    await a.selectNote(id); await a.edit(text: "old\nmore"); await lib.refresh()
    try await one()
    lib.listener.noteChanged(id: id, source: .sync)
    try await one()
    lib.listener.notesChanged()
    try await one()
    try await eventually { h.text == "old\nmore" }
}

@Test func historyChosenVersionThatGrewIsFollowed() {
    let new = [version("c", at: 300), version("b2", at: 250), version("a", at: 100), version("z", at: nil)]
    #expect(stillChosen(version("a", at: 100), in: new)?.version == "a")
    #expect(stillChosen(version("b", at: 200), in: new)?.version == "b2")
    #expect(stillChosen(version("z", at: nil), in: new)?.version == "z")
    #expect(stillChosen(version("gone", at: nil), in: new) == nil)
    #expect(stillChosen(version("gone", at: 999), in: new) == nil)
    #expect(stillChosen(version("a", at: 100), in: []) == nil)
}

@MainActor @Test func historyNewestVersionCannotBeRestored() async throws {
    let (lib, b, _, old) = try await historySetup()
    let h = try await history(b)
    #expect(h.versions.count == 1 && !h.canRestore && !h.hasOlder && h.highlight)
    await b.restoreVersion(old)   // the current text: nothing added
    await b.edit(text: "new")
    let id = try #require(b.selectedNoteId)
    try await lib.run { _ = try $0.restoreVersion(id: id, version: old) }
    let again = try await history(b)
    #expect(again.versions.count == 2 && !again.canRestore && again.text == "old")
    await again.choose(again.versions[1])
    #expect(again.canRestore && again.text == "new")
}

@MainActor @Test func historyLoadsOlderVersions() async throws {
    let (lib, b, id, a) = try await historySetup("a")
    // Restores in a row merge into one change: an edit between keeps each a version.
    try await lib.run { s in
        for _ in 0..<205 {
            _ = try s.applyEdit(id: id, edits: [TextEdit(from: 0, to: 0, insert: "x")], baseVersion: nil)
            _ = try s.restoreVersion(id: id, version: a)
        }
    }
    let all = try await lib.run { s in
        let first = try s.history(id: id, before: nil)
        return first.count + (try s.history(id: id, before: first.last!.version)).count
    }
    let h = try await history(b)
    #expect(h.versions.count == 200 && h.hasOlder)
    await h.showOlder()
    #expect(h.versions.count == all && !h.hasOlder && all > 205)
    await h.choose(h.versions[all - 1])
    let chosen = h.chosen?.version
    await h.load()
    #expect(h.versions.count == all && h.chosen?.version == chosen)
}

@MainActor @Test func historyClosesWhenTheNoteLocks() async throws {
    let (lib, b, _, _) = try await historySetup("secret")
    _ = try await lib.setUpLock(password: "correct horse", hint: nil, vaultRecoveryKey: nil)
    let h = try await history(b)
    // Locked with the keys still held, so the core would still answer a late load.
    await b.lockSelectedNote()
    #expect(b.history == nil && h.versions.isEmpty && h.text.isEmpty && h.lines.isEmpty && h.chosen == nil)
    await h.load()
    await h.showOlder()
    #expect(h.versions.isEmpty && h.text.isEmpty)
    let again = try await history(b)
    #expect(again.text == "secret")
    await lib.lockNow()
    #expect(b.history == nil && b.links.isEmpty && again.versions.isEmpty && again.text.isEmpty)
    b.showHistory()
    #expect(b.history == nil)
}

@MainActor @Test func historyClosesWithTheNote() async throws {
    let (_, b, _, _) = try await historySetup()
    let h = try await history(b)
    await b.createNote()
    // The sheet still shows it while it closes; only late answers are ignored.
    #expect(b.history == nil && h.versions.count == 1 && h.text == "old")
    let asked = h.loads
    await h.load()
    #expect(h.loads == asked)
    b.showHistory()
    b.closeHistory()
    #expect(b.history == nil)
}

@MainActor @Test func historyOfTheSameNoteIsNotOpenedAgain() async throws {
    let (_, b, _, _) = try await historySetup()
    let h = try await history(b)
    b.showHistory()
    #expect(b.history === h && h.id == ObjectIdentifier(h))
}

@MainActor @Test func historySaysWhenTheListAndTheTextHaveArrived() async throws {
    let (lib, b, _, _) = try await historySetup()
    await lib.refresh()   // or the typing's late refresh loads a second time
    b.showHistory()
    let h = try #require(b.history)
    #expect(!h.isListed && !h.isLoaded)
    // showHistory's own load is enough: nobody has to ask again.
    for _ in 0..<500 where !h.isLoaded { try await Task.sleep(for: .milliseconds(10)) }
    #expect(h.isListed && h.loads == 1 && h.text == "old")
    await h.choose(try #require(h.versions.first))
    #expect(h.isLoaded)
    h.drop()
    #expect(!h.isLoaded && h.versions.isEmpty && h.text.isEmpty)
}

@Test func historyLabels() {
    var cal = Calendar(identifier: .gregorian)
    cal.timeZone = TimeZone(identifier: "UTC")!
    cal.locale = Locale(identifier: "en_GB")
    let now = Date(timeIntervalSince1970: 1_798_200_000)   // 25 Dec 2026, 12:00
    func ms(_ back: Double) -> Int64 { Int64((now.timeIntervalSince1970 - back) * 1000) }

    #expect(versionWho(version("", at: nil, device: "iMac")) == "You on iMac")
    #expect(versionWho(version("", at: nil)) == "You")
    #expect(versionWho(version("", at: nil, device: "")) == "You")
    #expect(versionWho(version("", at: nil, device: "iMac", agent: "Claude Code")) == "Claude Code · agent edit")
    #expect(versionWho(version("", at: nil, source: "applenotes")) == "Imported from Apple Notes")
    #expect(versionWho(version("", at: nil, source: "folder")) == "Imported from Markdown files")
    #expect(versionWho(version("", at: nil, source: "bear")) == "Imported from Bear")

    func size(_ a: UInt32, _ r: UInt32, oldest: Bool = false) -> String {
        versionSize(version("", at: nil, added: a, removed: r), oldest: oldest)
    }
    #expect(size(2, 0) == "+2 lines" && size(1, 0) == "+1 line")
    #expect(size(0, 3) == "−3 lines" && size(0, 1) == "−1 line")
    #expect(size(2, 3) == "+2 −3 lines")
    #expect(size(5, 0, oldest: true) == "created")
    #expect(size(0, 0) == "no change")

    let since = sinceLine([DiffLine(kind: .added, text: "a"), DiffLine(kind: .added, text: "b"),
                           DiffLine(kind: .same, text: "c"), DiffLine(kind: .removed, text: "d")])
    #expect(since.added == "+2 lines added since" && since.removed == "−1 removed")

    // Times as recorded: missing, a fast clock's future, and outside the calendar.
    let all = [version("future", at: ms(-30 * 86400)), version("today", at: ms(60)), version("huge", at: .max),
               version("y", at: ms(86400)), version("old", at: ms(10 * 86400)), version("tiny", at: .min),
               version("none", at: nil), version("skewed", at: ms(120)), version("first", at: nil)]
    let days = versionDays(all, now: now, calendar: cal)
    #expect(days.map(\.0) == ["24 Jan 2027", "Today", "No date", "Yesterday", "15 Dec 2026", "Earlier"])
    #expect(days.map { $0.1.map(\.version) }
        == [["future"], ["today", "skewed"], ["huge", "tiny", "none"], ["y"], ["old"], ["first"]])
    #expect(versionDays([], now: now, calendar: cal).isEmpty)
}
