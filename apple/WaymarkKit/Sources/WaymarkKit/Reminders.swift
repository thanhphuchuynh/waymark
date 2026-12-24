import Foundation

// Labels, quick choices, groups and sorting for reminders and due dates.

public struct QuickChoice: Equatable, Sendable {
    public let label: String
    public let date: Date
}

/// The reminder panel's shortcuts: Later today, Tomorrow, This weekend, Next week.
public func quickChoices(now: Date, calendar: Calendar = .current) -> [QuickChoice] {
    let cal = calendar
    func at(_ hour: Int, on day: Date) -> Date { cal.date(bySettingHour: hour, minute: 0, second: 0, of: day)! }
    let today = cal.startOfDay(for: now)
    let tomorrow = cal.date(byAdding: .day, value: 1, to: today)!
    let later = now > at(15, on: today) ? now.addingTimeInterval(3 * 3600) : at(18, on: today)
    let nine = { (weekday: Int, after: Date) in
        cal.nextDate(after: after, matching: DateComponents(hour: 9, minute: 0, second: 0, weekday: weekday), matchingPolicy: .nextTime)!
    }
    return [
        QuickChoice(label: "Later today", date: later),
        QuickChoice(label: "Tomorrow", date: at(9, on: tomorrow)),
        QuickChoice(label: "This weekend", date: nine(7, now)),
        // The first Monday after today, so never later today.
        QuickChoice(label: "Next week", date: nine(2, tomorrow.addingTimeInterval(-1))),
    ]
}

public func repeatLabel(_ r: Repeat) -> String? {
    switch r {
    case .none: nil
    case .daily: "every day"
    case .weekdays: "every weekday"
    case .weekly: "every week"
    case .monthly: "every month"
    case .yearly: "every year"
    }
}

/// "Fri 26 Dec, 18:00" in the locale's order and 12/24 h; the year only when it isn't this year's.
func reminderTime(_ date: Date, now: Date, locale: Locale, zone: TimeZone) -> String {
    var cal = Calendar(identifier: .gregorian)
    cal.timeZone = zone
    let style = Date.FormatStyle(locale: locale, calendar: cal, timeZone: zone)
    var day = style.weekday(.abbreviated).day().month(.abbreviated)
    if cal.component(.year, from: date) != cal.component(.year, from: now) { day = day.year() }
    return date.formatted(day) + ", " + date.formatted(style.hour().minute())
}

/// The first occurrence of a definition, as an instant.
func firstOccurrence(_ r: Reminder) -> Date? {
    let f = DateFormatter()
    f.locale = Locale(identifier: "en_US_POSIX")
    f.dateFormat = "yyyy-MM-dd'T'HH:mm"
    f.timeZone = TimeZone(identifier: r.zone)
    return f.date(from: r.at)
}

/// `at` as wall-clock time in `zone`, the form the core stores: `2026-12-26T18:00`.
func localTime(_ at: Date, in zone: TimeZone) -> String {
    let f = DateFormatter()
    f.locale = Locale(identifier: "en_US_POSIX")
    f.dateFormat = "yyyy-MM-dd'T'HH:mm"
    f.timeZone = zone
    return f.string(from: at)
}

func instant(ms: Int64) -> Date { Date(timeIntervalSince1970: Double(ms) / 1000) }

/// The chip: "Fri 26 Dec, 18:00 · every week", shown in `zone` (the device's).
/// The time is the due occurrence, else the next one, else the first.
public func reminderLabel(_ view: ReminderView?, _ r: Reminder, now: Date, locale: Locale = .current, zone: TimeZone = .current) -> String {
    let at = (view?.dueAt ?? view?.nextAt).map { instant(ms: $0) } ?? firstOccurrence(r) ?? now
    var parts = [reminderTime(at, now: now, locale: locale, zone: zone)]
    if let rep = repeatLabel(r.repeat) { parts.append(rep) }
    if let n = view?.missed, n > 0 { parts.append(n == 1 ? "missed 1 time" : "missed \(n) times") }
    return parts.joined(separator: " · ")
}

/// "Fri 26 Dec" for a `YYYY-MM-DD` due date.
public func dueLabel(_ due: String, now: Date = .now, locale: Locale = .current) -> String {
    let utc = TimeZone(identifier: "UTC")!
    let f = DateFormatter()
    f.locale = Locale(identifier: "en_US_POSIX")
    f.dateFormat = "yyyy-MM-dd"
    f.timeZone = utc
    guard let d = f.date(from: due) else { return due }
    var cal = Calendar(identifier: .gregorian)
    cal.timeZone = utc
    var style = Date.FormatStyle(locale: locale, calendar: cal, timeZone: utc).weekday(.abbreviated).day().month(.abbreviated)
    if cal.component(.year, from: d) != Calendar.current.component(.year, from: now) { style = style.year() }
    return d.formatted(style)
}

public enum ChipTone: Sendable { case plain, today, overdue }

public func chipTone(_ view: ReminderView) -> ChipTone {
    switch view.bucket {
    case .overdue: .overdue
    case .today: .today
    case .upcoming: .plain
    }
}

/// Amber today, red overdue, plain once the note is completed or dropped.
public func dueTone(_ note: NoteSummary) -> ChipTone {
    if note.meta.status == .completed || note.meta.status == .dropped { return .plain }
    switch note.dueBucket {
    case .overdue: return .overdue
    case .today: return .today
    default: return .plain
    }
}

public func dueGroupTitle(_ b: DueBucket?) -> String {
    switch b {
    case .overdue: "Overdue"
    case .today: "Today"
    case .week: "This week"
    case .later: "Later"
    case nil: "No due date"
    }
}

public func reminderGroupTitle(_ b: ReminderBucket) -> String {
    switch b {
    case .overdue: "Overdue"
    case .today: "Today"
    case .upcoming: "Upcoming"
    }
}

/// Group by Due Date: Overdue, Today, This week, Later, No due date; empty groups left out.
public func dueSections(_ notes: [NoteSummary]) -> [(DueBucket?, [NoteSummary])] {
    let order: [DueBucket?] = [.overdue, .today, .week, .later, nil]
    return order.compactMap { b in
        let n = notes.filter { $0.dueBucket == b }
        return n.isEmpty ? nil : (b, n)
    }
}

/// The review sheet's line for an agent's change to the due date or reminder.
public func metaChangeLine(_ c: AgentMetaChange, now: Date = .now, locale: Locale = .current, zone: TimeZone = .current) -> String {
    switch c {
    case .reminderSet(let r): "Set a reminder: " + reminderTime(firstOccurrence(r) ?? now, now: now, locale: locale, zone: zone)
    case .reminderRemoved: "Removed the reminder"
    case .dueSet(let d): "Set the due date: " + dueLabel(d, now: now, locale: locale)
    case .dueRemoved: "Removed the due date"
    }
}
