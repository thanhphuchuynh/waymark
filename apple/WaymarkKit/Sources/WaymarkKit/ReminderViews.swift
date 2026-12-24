import SwiftUI
#if os(iOS)
import UIKit
#endif

extension ChipTone {
    var color: Color {
        switch self {
        case .plain: .secondary
        case .today: .orange
        case .overdue: .red
        }
    }
}

/// "⏰ Fri 26 Dec, 18:00 · every week", amber today and red overdue. `onRemove` adds the ×.
public struct ReminderChip: View {
    let note: NoteSummary
    let onRemove: (() -> Void)?
    public init(note: NoteSummary, onRemove: (() -> Void)? = nil) {
        self.note = note; self.onRemove = onRemove
    }
    public var body: some View {
        if let r = note.meta.reminder {
            let tone = note.reminder.map(chipTone) ?? .plain
            let label = reminderLabel(note.reminder, r, now: .now)
            Chip(icon: "alarm", text: label, tone: tone, onRemove: onRemove, removeLabel: "Remove reminder")
        }
    }
}

/// "📅 Fri 26 Dec", amber today and red overdue until the note is completed or dropped.
public struct DueChip: View {
    let note: NoteSummary
    let onRemove: (() -> Void)?
    public init(note: NoteSummary, onRemove: (() -> Void)? = nil) {
        self.note = note; self.onRemove = onRemove
    }
    public var body: some View {
        if let d = note.meta.due {
            Chip(icon: "calendar", text: dueLabel(d), tone: dueTone(note), onRemove: onRemove, removeLabel: "Remove due date")
        }
    }
}

private struct Chip: View {
    let icon: String, text: String, tone: ChipTone
    let onRemove: (() -> Void)?
    let removeLabel: String
    var body: some View {
        HStack(spacing: 4) {
            Image(systemName: icon)
            Text(text).lineLimit(1)
            if let onRemove {
                Button(action: onRemove) { Image(systemName: "xmark") }
                    .buttonStyle(.plain)
                    .accessibilityLabel(removeLabel)
            }
        }
        .font(.caption)
        .foregroundStyle(tone.color)
        .padding(.horizontal, 6).padding(.vertical, 2)
        .background(tone.color.opacity(0.12), in: Capsule())
    }
}

/// Opens the system's notification settings for Waymark.
struct NotificationsOffNote: View {
    @Environment(\.openURL) private var openURL
    var body: some View {
        HStack {
            Label("Notifications are off for Waymark", systemImage: "bell.slash")
            Spacer()
            Button(settingsTitle) { if let url = settingsURL { openURL(url) } }
        }
        .font(.callout)
        .foregroundStyle(.secondary)
    }
    #if os(iOS)
    private var settingsTitle: String { "Open Settings" }
    private var settingsURL: URL? { URL(string: UIApplication.openNotificationSettingsURLString) }
    #else
    private var settingsTitle: String { "Open System Settings" }
    private var settingsURL: URL? { URL(string: "x-apple.systempreferences:com.apple.Notifications-Settings.extension") }
    #endif
}

/// The reminder panel: quick choices, date and time, Repeat, Message, Cancel and Set Reminder,
/// and Remove Reminder for a note that has one. Each app presents it in its own sheet.
public struct ReminderForm: View {
    let existing: Reminder?
    let notificationsOff: Bool
    let onSet: (Date, Repeat, String?) -> Void
    let onRemove: () -> Void
    let onCancel: () -> Void
    @State private var date: Date
    @State private var rep: Repeat
    @State private var message: String
    static let messageLimit = 200

    public init(existing: Reminder?, notificationsOff: Bool, now: Date = .now,
                onSet: @escaping (Date, Repeat, String?) -> Void, onRemove: @escaping () -> Void, onCancel: @escaping () -> Void) {
        self.existing = existing; self.notificationsOff = notificationsOff
        self.onSet = onSet; self.onRemove = onRemove; self.onCancel = onCancel
        _date = State(initialValue: existing.flatMap(firstOccurrence) ?? quickChoices(now: now)[1].date)
        _rep = State(initialValue: existing?.repeat ?? .none)
        _message = State(initialValue: existing?.message ?? "")
    }

    public var body: some View {
        Form {
            Section {
                ForEach(quickChoices(now: .now), id: \.label) { c in
                    Button { date = c.date } label: {
                        HStack {
                            Text(c.label)
                            Spacer()
                            Text(c.date.formatted(.dateTime.weekday(.abbreviated).hour().minute())).foregroundStyle(.secondary)
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .frame(minHeight: 44)
                }
            }
            Section {
                DatePicker("Date", selection: $date, displayedComponents: [.date, .hourAndMinute])
                Picker("Repeat", selection: $rep) {
                    Text("Never").tag(Repeat.none)
                    ForEach([Repeat.daily, .weekdays, .weekly, .monthly, .yearly], id: \.self) { r in
                        Text(repeatLabel(r)!.capitalizedFirst).tag(r)
                    }
                }
                VStack(alignment: .trailing, spacing: 2) {
                    TextField("Message", text: $message, axis: .vertical)
                        .onChange(of: message) { _, m in if m.count > Self.messageLimit { message = String(m.prefix(Self.messageLimit)) } }
                    Text("\(message.count)/\(Self.messageLimit)").font(.caption2).foregroundStyle(.secondary)
                }
            }
            if notificationsOff { Section { NotificationsOffNote() } }
            Section {
                HStack {
                    if existing != nil { Button("Remove Reminder", role: .destructive, action: onRemove) }
                    Spacer()
                    Button("Cancel", role: .cancel, action: onCancel).keyboardShortcut(.cancelAction)
                    Button("Set Reminder") {
                        let m = message.trimmingCharacters(in: .whitespacesAndNewlines)
                        onSet(date, rep, m.isEmpty ? nil : m)
                    }
                    .keyboardShortcut(.defaultAction)
                }
            }
        }
    }
}

/// The due date panel: a date, "Remind me at 09:00 that day", and Remove Due Date.
public struct DueForm: View {
    let hasDue: Bool
    let reminder: Reminder?
    let onSet: (DateComponents, Bool?) -> Void
    let onRemove: () -> Void
    let onCancel: () -> Void
    @State private var date: Date
    @State private var remind: Bool

    /// `reminder`: the note's. A hand-set one (not made from the due date) starts the toggle off.
    /// `onSet` gets the `remind` for `Library.setDue`.
    public init(due: String?, reminder: Reminder?,
                onSet: @escaping (DateComponents, Bool?) -> Void, onRemove: @escaping () -> Void, onCancel: @escaping () -> Void) {
        hasDue = due != nil
        self.reminder = reminder
        self.onSet = onSet; self.onRemove = onRemove; self.onCancel = onCancel
        let parts = due?.split(separator: "-").compactMap { Int($0) } ?? []
        let given = parts.count == 3 ? Calendar.current.date(from: DateComponents(year: parts[0], month: parts[1], day: parts[2])) : nil
        _date = State(initialValue: given ?? .now)
        _remind = State(initialValue: Self.toggleStartsOn(reminder))
    }

    static func toggleStartsOn(_ r: Reminder?) -> Bool { r?.fromDue ?? true }

    /// nil for a toggle left as it was, so re-saving keeps the reminder (and what's Done) as it is;
    /// true when it's on with no reminder from the due date to keep.
    static func remindChoice(toggle: Bool, reminder: Reminder?) -> Bool? {
        if toggle != toggleStartsOn(reminder) { return toggle }
        return toggle && reminder?.fromDue != true ? true : nil
    }

    public var body: some View {
        Form {
            DatePicker("Due", selection: $date, displayedComponents: .date)
            Toggle("Remind me at 09:00 that day", isOn: $remind)
            HStack {
                if hasDue { Button("Remove Due Date", role: .destructive, action: onRemove) }
                Spacer()
                Button("Cancel", role: .cancel, action: onCancel).keyboardShortcut(.cancelAction)
                Button("Set Due Date") {
                    onSet(Calendar.current.dateComponents([.year, .month, .day], from: date),
                          Self.remindChoice(toggle: remind, reminder: reminder))
                }
                .keyboardShortcut(.defaultAction)
            }
        }
    }
}

extension String {
    var capitalizedFirst: String { prefix(1).uppercased() + dropFirst() }
}
