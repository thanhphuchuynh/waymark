import SwiftUI
import WaymarkKit

private let undoRefused = "You've edited these lines since; undo them by hand."

/// The Mac's review sheet on the phone: the agent's changes as lines, with Undo agent edit and Keep.
struct AgentReviewView: View {
    let review: AgentReview
    let browser: Browser
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    ForEach(Array(review.changes.enumerated()), id: \.offset) { _, line in DiffRow(line: line) }
                }
                .textSelection(.enabled)
            }
            .safeAreaInset(edge: .bottom) {
                VStack(spacing: 8) {
                    ForEach(Array(review.metaChanges.enumerated()), id: \.offset) { _, change in
                        Label(metaChangeLine(change), systemImage: "calendar.badge.clock").font(.callout)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    if review.undo == .userEditedSince {
                        Text(undoRefused).font(.callout).foregroundStyle(.secondary)
                    }
                    Button("Undo agent edit") { Task { await browser.undoAgentEdit(); dismiss() } }
                        .buttonStyle(.bordered)
                        .disabled(review.undo != .ready)
                }
                .frame(maxWidth: .infinity)
                .padding()
                .background(.bar)
            }
            .navigationTitle("Changes by \(review.agent)")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Keep") { Task { await browser.keepAgentEdits(); dismiss() } }
                }
            }
        }
    }
}

private struct DiffRow: View {
    let line: DiffLine
    var body: some View {
        let (sign, tint): (String, Color) = switch line.kind {
        case .removed: ("−", .red)
        case .added: ("+", .green)
        case .same: (" ", .clear)
        }
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Text(sign).foregroundStyle(tint == .clear ? Color.secondary : tint)
            Text(line.text.isEmpty ? " " : line.text)
        }
        .font(.system(.callout, design: .monospaced))
        .padding(.horizontal).padding(.vertical, 1)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(tint.opacity(0.12))
        .accessibilityElement(children: .combine)
        .accessibilityLabel("\(line.kind == .added ? "Added" : line.kind == .removed ? "Removed" : "Unchanged"): \(line.text)")
    }
}
