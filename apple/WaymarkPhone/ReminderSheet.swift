import SwiftUI
import WaymarkKit

/// The reminder or due date sheet for the note `sheet` names: the Mac's forms, in a sheet.
struct ReminderSheet: View {
    let sheet: MetaSheet
    let library: Library
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let meta = library.allNotes.first { $0.meta.id == sheet.noteId }?.meta
        NavigationStack {
            Group {
                switch sheet {
                case .reminder(let id):
                    ReminderForm(existing: meta?.reminder, notificationsOff: library.notificationsOff,
                                 onSet: { at, rep, message in close { await library.setReminder(id: id, at: at, repeat: rep, message: message) } },
                                 onRemove: { close { await library.clearReminder(id: id) } },
                                 onCancel: { dismiss() })
                case .due(let id):
                    DueForm(due: meta?.due, reminder: meta?.reminder,
                            onSet: { date, remind in close { await library.setDue(id: id, date: date, remind: remind) } },
                            onRemove: { close { await library.setDue(id: id, date: nil, remind: nil) } },
                            onCancel: { dismiss() })
                }
            }
            // Each its own 44 pt target: a list row would otherwise run every button in it at once.
            .buttonStyle(.bordered)
            .controlSize(.large)
            .navigationTitle(sheet.isReminder ? "Remind Me" : "Due Date")
            .navigationBarTitleDisplayMode(.inline)
        }
        .presentationDetents(sheet.isReminder ? [.large] : [.medium, .large])
    }

    private func close(_ action: @escaping @MainActor () async -> Void) {
        dismiss()
        Task { await action() }
    }
}

private extension MetaSheet {
    var isReminder: Bool { if case .reminder = self { true } else { false } }
}
