import SwiftUI
import WaymarkKit

/// "Claude Code changed 2 lines · 4 min ago · Review", above the text.
struct AgentBar: View {
    let review: AgentReview
    let showReview: () -> Void

    var body: some View {
        HStack(spacing: 8) {
            Circle().fill(agentAmber).frame(width: 6, height: 6)
            TimelineView(.everyMinute) { ctx in
                Text("\(agentLine(review, now: ctx.date)) ·").foregroundStyle(.secondary)
            }
            Button("Review", action: showReview)
        }
        .font(.callout)
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal)
        .padding(.vertical, 6)
    }
}
