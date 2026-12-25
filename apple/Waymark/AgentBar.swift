import SwiftUI
import WaymarkKit

private let undoRefused = "You've edited these lines since; undo them by hand."

/// "Claude Code changed 2 lines · 4 min ago · Show changes · Undo agent edit", under the title.
struct AgentBar: View {
    let review: AgentReview
    let browser: Browser
    @Binding var showChanges: Bool

    var body: some View {
        HStack(spacing: 8) {
            Circle().fill(Accent.current).frame(width: 6, height: 6)
            TimelineView(.everyMinute) { ctx in
                Text(agentLine(review, now: ctx.date)).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
            }
            Button("Show changes") { showChanges = true }
            Button("Undo agent edit") { Task { await browser.undoAgentEdit() } }
                .disabled(review.undo != .ready)
                .help(review.undo == .userEditedSince ? undoRefused : "Take back the agent's changes, keeping yours")
        }
        .buttonStyle(.link)
        .font(.callout)
        .accessibilityElement(children: .contain)
    }
}

/// The agent's changes as lines (MacStates panel 6), with Undo agent edit and Keep.
struct ReviewSheet: View {
    let review: AgentReview
    let browser: Browser
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Changes by \(review.agent)").font(.title3.bold())
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(Array(review.changes.enumerated()), id: \.offset) { _, line in DiffRow(line: line) }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .frame(minHeight: 160, maxHeight: 420)
            .background(.background.secondary, in: RoundedRectangle(cornerRadius: 6))
            ForEach(Array(review.metaChanges.enumerated()), id: \.offset) { _, change in
                Label(metaChangeLine(change), systemImage: "calendar.badge.clock").font(.callout)
            }
            if review.undo == .userEditedSince {
                Text(undoRefused).font(.callout).foregroundStyle(.secondary)
            }
            HStack {
                Button("Undo agent edit") { Task { await browser.undoAgentEdit(); dismiss() } }
                    .disabled(review.undo != .ready)
                Spacer()
                Button("Close") { dismiss() }.keyboardShortcut(.cancelAction)
                Button("Keep") { Task { await browser.keepAgentEdits(); dismiss() } }.keyboardShortcut(.defaultAction)
            }
        }
        .padding(20)
        .frame(width: 560)
    }
}

struct DiffRow: View {
    let line: DiffLine
    var body: some View {
        let (sign, tint): (String, Color) = switch line.kind {
        case .removed: ("−", .red)
        case .added: ("+", .green)
        case .same: (" ", .clear)
        }
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Text(sign).foregroundStyle(tint == .clear ? Color.secondary : tint)
            Text(line.text.isEmpty ? " " : line.text).strikethrough(line.kind == .removed).textSelection(.enabled)
        }
        .font(.system(.body, design: .monospaced))
        .padding(.horizontal, 8).padding(.vertical, 1)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(tint.opacity(0.12))
        .accessibilityLabel("\(line.kind == .added ? "Added" : line.kind == .removed ? "Removed" : "Unchanged"): \(line.text)")
    }
}
