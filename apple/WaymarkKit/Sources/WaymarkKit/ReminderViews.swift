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
                Button(action: onRemove) {
                    Image(systemName: "xmark")
                        #if os(iOS)
                        .frame(width: 44, height: 44)   // a finger's target
                        .contentShape(Rectangle())
                        #endif
                }
                .buttonStyle(.plain)
                #if os(iOS)
                .padding(.vertical, -14).padding(.horizontal, -16)   // laid out at the glyph's size: the capsule stays small
                #endif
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

    /// Whole characters, up to the limit the core checks: it counts Unicode scalars, so a
    /// family emoji counts as five.
    static func limited(_ m: String) -> String {
        guard m.unicodeScalars.count > messageLimit else { return m }
        var out = "", n = 0
        for c in m {
            n += c.unicodeScalars.count
            if n > messageLimit { break }
            out.append(c)
        }
        return out
    }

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
                        .onChange(of: message) { _, m in let cut = Self.limited(m); if cut != m { message = cut } }
                    Text("\(message.unicodeScalars.count)/\(Self.messageLimit)").font(.caption2).foregroundStyle(.secondary)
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
    let due: String?
    let reminder: Reminder?
    let onSet: (DateComponents, Bool?) -> Void
    let onRemove: () -> Void
    let onCancel: () -> Void
    @State private var date: Date
    @State private var remind: Bool

    /// `reminder`: the note's; with `due` it sets where the toggle starts (`toggleStartsOn`).
    /// `onSet` gets the `remind` for `Library.setDue`.
    public init(due: String?, reminder: Reminder?,
                onSet: @escaping (DateComponents, Bool?) -> Void, onRemove: @escaping () -> Void, onCancel: @escaping () -> Void) {
        self.due = due
        self.reminder = reminder
        self.onSet = onSet; self.onRemove = onRemove; self.onCancel = onCancel
        let parts = due?.split(separator: "-").compactMap { Int($0) } ?? []
        let given = parts.count == 3 ? Calendar.current.date(from: DateComponents(year: parts[0], month: parts[1], day: parts[2])) : nil
        _date = State(initialValue: given ?? .now)
        _remind = State(initialValue: Self.toggleStartsOn(due: due, reminder: reminder))
    }

    /// With a due date: whether a reminder made from it exists. Without one: on, unless hand-set.
    static func toggleStartsOn(due: String?, reminder r: Reminder?) -> Bool {
        due != nil ? r?.fromDue == true : r?.fromDue != false
    }

    /// nil for an untouched toggle on a note that had a due date, so re-saving keeps the reminder
    /// (and what's Done) as it is; otherwise the toggle's value.
    static func remindChoice(toggle: Bool, due: String?, reminder: Reminder?) -> Bool? {
        due != nil && toggle == toggleStartsOn(due: due, reminder: reminder) ? nil : toggle
    }

    public var body: some View {
        Form {
            DatePicker("Due", selection: $date, displayedComponents: .date)
            Toggle("Remind me at 09:00 that day", isOn: $remind)
            HStack {
                if due != nil { Button("Remove Due Date", role: .destructive, action: onRemove) }
                Spacer()
                Button("Cancel", role: .cancel, action: onCancel).keyboardShortcut(.cancelAction)
                Button("Set Due Date") {
                    onSet(Calendar.current.dateComponents([.year, .month, .day], from: date),
                          Self.remindChoice(toggle: remind, due: due, reminder: reminder))
                }
                .keyboardShortcut(.defaultAction)
            }
        }
    }
}

extension String {
    var capitalizedFirst: String { prefix(1).uppercased() + dropFirst() }
}
