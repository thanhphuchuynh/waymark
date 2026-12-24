import SwiftUI
import WaymarkKit

/// Title, two lines of text, then the date and marks.
struct NoteRow: View {
    let note: NoteSummary
    /// The Reminders list: where the note lives.
    var notebook: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 4) {
                if note.meta.pinned { Image(systemName: "pin.fill").font(.caption2).foregroundStyle(.secondary) }
                if note.meta.locked {
                    Image(systemName: "lock.fill").font(.caption2).foregroundStyle(.secondary).accessibilityLabel("Locked")
                }
                Text(note.meta.title.isEmpty ? "Untitled" : note.meta.title).font(.headline).lineLimit(1)
            }
            if let found = note.foundIn {
                Text(found.label).font(.caption2.weight(.semibold))
                    .padding(.horizontal, 6).padding(.vertical, 1)
                    .foregroundStyle(.blue)
                    .background(.blue.opacity(0.15), in: .rect(cornerRadius: 4))
            }
            if !note.snippet.isEmpty {
                Text(note.snippet).font(.subheadline).foregroundStyle(.secondary).lineLimit(2)
            }
            HStack(spacing: 6) {
                TimelineView(.periodic(from: .now, by: 60)) { c in Text(noteDate(note.meta.updatedAt, now: c.date)) }
                if let s = note.meta.status { Circle().fill(s.color).frame(width: 6, height: 6).accessibilityLabel(s.label) }
                ForEach(note.meta.tags.prefix(3), id: \.self) { Text("#\($0)") }
                if note.meta.agent {
                    Label("Agent", systemImage: "sparkle").font(.caption2.weight(.semibold)).foregroundStyle(agentAmber)
                        .accessibilityLabel("Changed by an agent")
                }
                if let notebook { Text(notebook) }
            }
            .font(.caption).foregroundStyle(.secondary).lineLimit(1)
            if note.reminder != nil || note.meta.due != nil {
                HStack(spacing: 4) {
                    if note.reminder != nil { ReminderChip(note: note) }
                    DueChip(note: note)
                }
            }
        }
        .padding(.vertical, 2)
    }
}
