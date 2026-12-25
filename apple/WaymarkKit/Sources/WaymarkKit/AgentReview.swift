import Foundation

/// A note's unreviewed agent edits, as the agent line, line tints and review sheet show them.
public struct AgentReview: Equatable, Sendable {
    public let agent: String        // the last edit's agent; "Agents" when more than one name
    public let at: Int64            // the last edit's time (ms)
    public let lines: [Int]         // current-text line indices to tint
    public let changes: [DiffLine]  // for the review sheet
    public let undo: UndoCheck
    /// Due date and reminder changes, for the review sheet (`metaChangeLine`).
    public let metaChanges: [AgentMetaChange]
    public init(agent: String, at: Int64, lines: [Int], changes: [DiffLine], undo: UndoCheck, metaChanges: [AgentMetaChange] = []) {
        self.agent = agent; self.at = at; self.lines = lines; self.changes = changes; self.undo = undo; self.metaChanges = metaChanges
    }
}

/// "Claude Code changed 2 lines · 4 min ago".
public func agentLine(_ r: AgentReview, now: Date) -> String {
    let n = max(r.lines.count, r.changes.filter { $0.kind == .added }.count)
    var when = noteDate(r.at, now: now)
    if when == "Just now" { when = "just now" }
    return "\(r.agent) changed \(n) \(n == 1 ? "line" : "lines") · \(when)"
}

extension Session {
    /// Everything the review needs in one call; `nil` when nothing is unreviewed.
    func agentReview(_ id: String) throws -> AgentReview? {
        let edits = try agentEdits(id: id)
        guard let last = edits.last else { return nil }
        return AgentReview(agent: Set(edits.map(\.agent)).count > 1 ? "Agents" : last.agent,
                           at: last.at,
                           lines: try agentLines(id: id).map(Int.init),
                           changes: try agentChanges(id: id),
                           undo: try canUndoAgentEdit(id: id),
                           metaChanges: try agentMetaChanges(id: id))
    }
}
