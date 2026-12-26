import Foundation
import Network
import Testing
@testable import WaymarkKit

/// One tool call through the app's agent endpoint, the way `waymark-mcp` makes it.
func agentCall(_ dir: URL, agent: String, tool: String, args: [String: Any]) async throws -> String {
    let ep = try JSONSerialization.jsonObject(with: Data(contentsOf: dir.appending(path: "app-endpoint.json"))) as! [String: Any]
    let port = try #require(NWEndpoint.Port(rawValue: UInt16(ep["port"] as! Int)))
    var req = try JSONSerialization.data(withJSONObject: ["token": ep["token"]!, "agent": agent, "tool": tool, "args": args])
    req.append(0x0A)
    let c = NWConnection(host: "127.0.0.1", port: port, using: .tcp)
    c.start(queue: .global())
    defer { c.cancel() }
    c.send(content: req, completion: .contentProcessed { _ in })
    let data: Data = try await withCheckedThrowingContinuation { k in
        c.receiveMessage { d, _, _, e in
            if let e { k.resume(throwing: e) } else { k.resume(returning: d ?? Data()) }
        }
    }
    let reply = try JSONSerialization.jsonObject(with: data) as! [String: Any]
    if let ok = reply["ok"] as? String { return ok }
    throw WaymarkError.Invalid(message: reply["err"] as? String ?? "no reply")
}

/// A note "a\nb\nc" whose line 2 Claude Code rewrote to "B", with the editor showing it.
@MainActor
func agentSetup() async throws -> (Library, Browser, String, String) {
    let dir = tempVault(); let lib = await openLibrary(dir); let b = Browser(library: lib)
    await b.createNote(); let id = try #require(b.selectedNoteId)
    var editor = "a\nb\nc"; await b.edit(text: editor)
    // The user stopped typing a moment ago, so the agent's change is shown at once.
    try await Task.sleep(for: .milliseconds(350))
    _ = try await agentCall(dir, agent: "Claude Code", tool: "update_note", args: ["id": id, "body": "a\nB\nc"])
    lib.listener.noteChanged(id: id, source: .agent)
    try await settle(b, &editor)
    #expect(editor == "a\nB\nc")
    return (lib, b, id, editor)
}

@MainActor @Test func agentEditShowsALineAndTints() async throws {
    let (_, b, _, _) = try await agentSetup()
    let r = try #require(b.agentReview)
    #expect(r.agent == "Claude Code" && r.lines == [1] && r.undo == .ready)
    // As if at noon: just before midnight, 4 minutes later is another day.
    let noon = Calendar.current.startOfDay(for: Date(timeIntervalSince1970: 1_750_000_000)).addingTimeInterval(12 * 3600)
    let then = AgentReview(agent: r.agent, at: Int64(noon.timeIntervalSince1970 * 1000), lines: r.lines, changes: r.changes, undo: r.undo)
    #expect(agentLine(then, now: noon + 240) == "Claude Code changed 1 line · 4 min ago")
}

@MainActor @Test func typingDoesNotClearTheMarker() async throws {
    var (_, b, _, editor) = try await agentSetup()
    editor += "\nmine"; await b.edit(text: editor); await b.flush()
    #expect(b.agentReview?.lines == [1])
}

@MainActor @Test func keepClearsTheMarker() async throws {
    let (lib, b, id, _) = try await agentSetup()
    await b.keepAgentEdits()
    #expect(b.agentReview == nil)
    #expect(try await body(lib, id) == "a\nB\nc")
}

@MainActor @Test func undoRevertsInTheEditor() async throws {
    var (lib, b, id, editor) = try await agentSetup()
    await b.undoAgentEdit()
    try await settle(b, &editor)
    #expect(editor == "a\nb\nc")
    #expect(b.agentReview == nil)
    #expect(try await body(lib, id) == "a\nb\nc")
}

@MainActor @Test func undoIsRefusedAfterTheUserRewroteTheLine() async throws {
    let (_, b, _, _) = try await agentSetup()
    await b.edit(text: "a\nmine\nc"); await b.flush()
    #expect(b.agentReview?.undo == .userEditedSince)
    #expect(b.agentReview?.lines == [])
}

@Test func twoAgentsAreNamedTogether() {
    let r = AgentReview(agent: "Agents", at: 0, lines: [0, 1], changes: [], undo: .ready)
    #expect(agentLine(r, now: Date(timeIntervalSince1970: 10)) == "Agents changed 2 lines · just now")
}

@MainActor @Test func undoInOneWindowReloadsTheOther() async throws {
    var (lib, a, id, _) = try await agentSetup()
    let b = Browser(library: lib)
    await b.selectNote(id)
    var other = "a\nB\nc"
    a.showingChanges = true
    await a.undoAgentEdit()
    #expect(a.showingChanges == false)
    try await settle(b, &other)
    #expect(other == "a\nb\nc")
    #expect(b.agentReview == nil)
    other += "\nz"; await b.edit(text: other)
    other += "y"; await b.edit(text: other)
    #expect(try await body(lib, id) == "a\nb\nc\nzy")
}
