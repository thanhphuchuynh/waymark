import SwiftUI
import WaymarkKit

/// The reminder sheet (⇧⌘R) or the due date sheet (⇧⌥⌘D) for the note `sheet` names.
struct MetaSheetView: View {
    let sheet: MetaSheet
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let meta = library.allNotes.first { $0.meta.id == sheet.noteId }?.meta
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
        .formStyle(.grouped)
        .frame(width: 420)
        .fixedSize(horizontal: false, vertical: true)
    }

    private func close(_ action: @escaping @MainActor () async -> Void) {
        dismiss()
        Task { await action() }
    }
}
