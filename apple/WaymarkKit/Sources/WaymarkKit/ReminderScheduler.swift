import Foundation
import UserNotifications

public enum NotificationAuth: Sendable { case notDetermined, denied, allowed }

/// What a notification button asks for.
public enum ReminderAction: String, Sendable { case open, done, snooze10, snooze60, tomorrow9 }

/// A request or banner the center holds. `key` (and `fireAt`, for pending ones) come from `userInfo`.
public struct Scheduled: Equatable, Sendable {
    public var id: String
    public var noteId: String
    public var key: String
    public var fireAt: Date?
    public init(id: String, noteId: String, key: String, fireAt: Date? = nil) {
        self.id = id; self.noteId = noteId; self.key = key; self.fireAt = fireAt
    }
}

/// One notification. Reminders are `reminder.<noteId>`; the missed summary is `reminders.overdue`
/// with an empty `noteId`.
public struct ReminderRequest: Equatable, Sendable {
    public var id: String
    public var noteId: String
    public var key: String
    public var fireAt: Date
    public var title: String
    public var subtitle: String
    public var body: String
}

/// `UNUserNotificationCenter` behind a protocol, so tests never post real notifications.
public protocol NotificationCenterClient: Sendable {
    func authorization() async -> NotificationAuth
    func requestAuthorization() async -> Bool
    func pending() async -> [Scheduled]
    func delivered() async -> [Scheduled]
    func add(_ r: ReminderRequest) async throws
    func remove(pending: [String], delivered: [String]) async
    func registerCategories()
    /// Becomes the delegate: button presses come to `handler` as (action, noteId, key).
    func listen(_ handler: @escaping @Sendable (ReminderAction, String, String) async -> Void)
}

let summaryId = "reminders.overdue"
private let reminderCategory = "reminder"

public final class SystemNotificationCenter: NSObject, NotificationCenterClient, UNUserNotificationCenterDelegate, @unchecked Sendable {
    /// Read only when used: `current()` fails in a process without a bundle (tests).
    private var center: UNUserNotificationCenter { .current() }
    private var handler: (@Sendable (ReminderAction, String, String) async -> Void)?

    public override init() {}

    public func authorization() async -> NotificationAuth {
        switch await center.notificationSettings().authorizationStatus {
        case .notDetermined: .notDetermined
        case .denied: .denied
        default: .allowed
        }
    }

    public func requestAuthorization() async -> Bool {
        (try? await center.requestAuthorization(options: [.alert, .sound])) ?? false
    }

    private static func scheduled(_ r: UNNotificationRequest) -> Scheduled {
        let info = r.content.userInfo
        return Scheduled(id: r.identifier, noteId: info["noteId"] as? String ?? "", key: info["key"] as? String ?? "",
                         fireAt: (info["fireAt"] as? Double).map { Date(timeIntervalSince1970: $0) })
    }

    public func pending() async -> [Scheduled] { await center.pendingNotificationRequests().map(Self.scheduled) }
    public func delivered() async -> [Scheduled] { await center.deliveredNotifications().map { Self.scheduled($0.request) } }

    public func add(_ r: ReminderRequest) async throws {
        let c = UNMutableNotificationContent()
        c.title = r.title
        c.subtitle = r.subtitle
        c.body = r.body
        c.sound = .default
        c.categoryIdentifier = r.noteId.isEmpty ? summaryId : reminderCategory
        c.userInfo = ["noteId": r.noteId, "key": r.key, "fireAt": r.fireAt.timeIntervalSince1970]
        // The OS doesn't repeat it: the next occurrence is scheduled after each change.
        let parts = Calendar.current.dateComponents([.era, .year, .month, .day, .hour, .minute, .second], from: r.fireAt)
        let trigger = r.fireAt > .now ? UNCalendarNotificationTrigger(dateMatching: parts, repeats: false) : nil
        try await center.add(UNNotificationRequest(identifier: r.id, content: c, trigger: trigger))
    }

    public func remove(pending: [String], delivered: [String]) async {
        if !pending.isEmpty { center.removePendingNotificationRequests(withIdentifiers: pending) }
        if !delivered.isEmpty { center.removeDeliveredNotifications(withIdentifiers: delivered) }
    }

    public func registerCategories() {
        let actions = [
            UNNotificationAction(identifier: ReminderAction.open.rawValue, title: "Open", options: [.foreground]),
            UNNotificationAction(identifier: ReminderAction.done.rawValue, title: "Done"),
            UNNotificationAction(identifier: ReminderAction.snooze10.rawValue, title: "Snooze 10 Minutes"),
            UNNotificationAction(identifier: ReminderAction.snooze60.rawValue, title: "Snooze 1 Hour"),
            UNNotificationAction(identifier: ReminderAction.tomorrow9.rawValue, title: "Tomorrow 09:00"),
        ]
        center.setNotificationCategories([
            UNNotificationCategory(identifier: reminderCategory, actions: actions, intentIdentifiers: []),
            UNNotificationCategory(identifier: summaryId, actions: [], intentIdentifiers: []),
        ])
    }

    public func listen(_ handler: @escaping @Sendable (ReminderAction, String, String) async -> Void) {
        self.handler = handler
        center.delegate = self
    }

    // Banners show while Waymark is in front, too.
    public func userNotificationCenter(_ center: UNUserNotificationCenter, willPresent notification: UNNotification) async -> UNNotificationPresentationOptions {
        [.banner, .list, .sound]
    }

    public func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse) async {
        let s = Self.scheduled(response.notification.request)
        let id = response.actionIdentifier
        guard id != UNNotificationDismissActionIdentifier else { return }
        let action = id == UNNotificationDefaultActionIdentifier ? .open : ReminderAction(rawValue: id) ?? .open
        await handler?(action, s.noteId, s.key)
    }
}

/// An in-memory center for tests and the phone's `-fakeNotifications` UI tests.
public final class FakeNotificationCenter: NotificationCenterClient, @unchecked Sendable {
    private let lock = NSLock()
    private var _auth: NotificationAuth
    private var _grants: Bool
    private var _pending: [String: ReminderRequest] = [:]
    private var _delivered: [Scheduled] = []
    private var _added: [ReminderRequest] = []
    private var _asked = 0
    private var _handler: (@Sendable (ReminderAction, String, String) async -> Void)?

    /// `grants`: the answer the user gives when asked.
    public init(auth: NotificationAuth = .notDetermined, grants: Bool = true) {
        _auth = auth; _grants = grants
    }

    private func locked<T>(_ body: () -> T) -> T { lock.lock(); defer { lock.unlock() }; return body() }

    /// Pending requests by id.
    public var requests: [String: ReminderRequest] { locked { _pending } }
    /// Every request ever added, in order.
    public var added: [ReminderRequest] { locked { _added } }
    /// How many times permission was asked.
    public var asked: Int { locked { _asked } }
    /// Shows a banner for a request, as the OS does when it fires.
    public func deliver(_ s: Scheduled) { locked { _delivered.append(s) } }
    public var deliveredIds: [String] { locked { _delivered.map(\.id) } }
    /// Presses a notification button.
    public func respond(_ a: ReminderAction, noteId: String, key: String) async {
        await locked { _handler }?(a, noteId, key)
    }

    public func authorization() async -> NotificationAuth { locked { _auth } }
    public func requestAuthorization() async -> Bool {
        locked { _asked += 1; _auth = _grants ? .allowed : .denied; return _grants }
    }
    public func pending() async -> [Scheduled] {
        locked { _pending.values.map { Scheduled(id: $0.id, noteId: $0.noteId, key: $0.key, fireAt: $0.fireAt) } }
    }
    public func delivered() async -> [Scheduled] { locked { _delivered } }
    public func add(_ r: ReminderRequest) async throws { locked { _pending[r.id] = r; _added.append(r) } }
    public func remove(pending: [String], delivered: [String]) async {
        locked {
            for id in pending { _pending[id] = nil }
            _delivered.removeAll { delivered.contains($0.id) }
        }
    }
    public func registerCategories() {}
    public func listen(_ handler: @escaping @Sendable (ReminderAction, String, String) async -> Void) { locked { _handler = handler } }
}

/// Keeps the notification center in step with the vault's reminders.
@MainActor
public final class ReminderScheduler {
    public let center: any NotificationCenterClient
    weak var library: Library?
    private let defaults: UserDefaults
    /// Nothing reaches the center before the app calls `start()`.
    private var started = false
    static let limit = 60

    init(center: any NotificationCenterClient, defaults: UserDefaults) {
        self.center = center
        self.defaults = defaults
    }

    /// Becomes the center's delegate and registers the buttons. Both apps call it at launch.
    public func start() {
        guard !started else { return }
        started = true
        center.registerCategories()
        center.listen { [weak self] a, id, key in await self?.handle(a, noteId: id, key: key) }
    }

    /// Schedules the next occurrence of the 60 soonest reminders, drops the rest, and takes
    /// down banners for occurrences that no longer apply (Done elsewhere, trashed, edited).
    public func reconcile() async {
        guard started, let lib = library else { return }
        if await center.authorization() == .denied { lib.notificationsOff = true }
        let live = lib.allNotes.filter { !$0.meta.trashed && $0.reminder != nil }
        let wanted = live.compactMap { n -> (NoteSummary, Int64, String)? in
            guard let at = n.reminder?.nextAt, let key = n.reminder?.nextKey else { return nil }
            return (n, at, key)
        }.sorted { $0.1 < $1.1 }.prefix(Self.limit)

        let pending = await center.pending().filter { $0.id.hasPrefix("reminder.") }
        let byId = Dictionary(pending.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
        var keep = Set<String>()
        for (n, at, key) in wanted {
            let id = "reminder.\(n.meta.id)"
            keep.insert(id)
            let fireAt = instant(ms: at)
            if let p = byId[id], p.key == key, let f = p.fireAt, abs(f.timeIntervalSince(fireAt)) < 1 { continue }
            let r = await request(n, fireAt: fireAt, key: key, lib)
            do { try await center.add(r) } catch { lib.report(error) }
        }
        let stale = pending.map(\.id).filter { !keep.contains($0) }

        let current = Dictionary(live.map { ($0.meta.id, Set([$0.reminder?.dueKey, $0.reminder?.nextKey].compactMap { $0 })) },
                                 uniquingKeysWith: { a, _ in a })
        let gone = await center.delivered().filter { $0.id.hasPrefix("reminder.") && !(current[$0.noteId]?.contains($0.key) ?? false) }.map(\.id)
        if !stale.isEmpty || !gone.isEmpty { await center.remove(pending: stale, delivered: gone) }
    }

    private func request(_ n: NoteSummary, fireAt: Date, key: String, _ lib: Library) async -> ReminderRequest {
        let m = n.meta
        let book = m.notebookId.flatMap { notebookName($0, in: lib.notebooks) } ?? "Inbox"
        var body = m.reminder?.message ?? ""
        if body.isEmpty, let text = try? await lib.run({ try $0.note(id: m.id).body }) { body = firstPlainLine(text) }
        return ReminderRequest(id: "reminder.\(m.id)", noteId: m.id, key: key, fireAt: fireAt,
                               title: m.title.isEmpty ? "Untitled" : m.title,
                               subtitle: [book, m.reminder.flatMap { repeatLabel($0.repeat) }].compactMap { $0 }.joined(separator: " · "),
                               body: body)
    }

    /// At launch and on wake: one notification for overdue occurrences nobody was shown yet.
    public func summarizeMissed() async {
        guard started, let lib = library else { return }
        let due = Set(lib.allNotes.filter { !$0.meta.trashed }.compactMap { $0.reminder?.dueKey })
        let announced = Set(defaults.stringArray(forKey: "announcedReminders") ?? [])
        let shown = Set(await center.delivered().map(\.key))
        let fresh = due.subtracting(announced).subtracting(shown)
        if !fresh.isEmpty {
            let title = fresh.count == 1 ? "1 reminder is overdue" : "\(fresh.count) reminders are overdue"
            let r = ReminderRequest(id: summaryId, noteId: "", key: "", fireAt: .now, title: title, subtitle: "", body: "")
            do { try await center.add(r) } catch { lib.report(error) }
        }
        // Only keys still due: the list stays as short as the overdue list.
        defaults.set(Array(due), forKey: "announcedReminders")
    }

    /// Asks for permission if it never was; `notificationsOff` follows the answer.
    public func ensurePermission() async -> Bool {
        guard started else { return false }
        let ok = switch await center.authorization() {
        case .allowed: true
        case .denied: false
        case .notDetermined: await center.requestAuthorization()
        }
        library?.notificationsOff = !ok
        return ok
    }

    public func handle(_ action: ReminderAction, noteId: String, key: String) async {
        guard let lib = library else { return }
        let now = Date.now
        switch action {
        case .open:
            if noteId.isEmpty { lib.openReminders = true } else { lib.openRequest = noteId }
        case .done: await lib.markDone(id: noteId, key: key)
        case .snooze10: await lib.snooze(id: noteId, until: now.addingTimeInterval(600))
        case .snooze60: await lib.snooze(id: noteId, until: now.addingTimeInterval(3600))
        case .tomorrow9:
            let cal = Calendar.current
            let tomorrow = cal.date(byAdding: .day, value: 1, to: cal.startOfDay(for: now))!
            await lib.snooze(id: noteId, until: cal.date(bySettingHour: 9, minute: 0, second: 0, of: tomorrow)!)
        }
    }
}

func notebookName(_ id: String, in books: [Notebook]) -> String? {
    for b in books {
        if b.id == id { return b.name }
        if let n = notebookName(id, in: b.children) { return n }
    }
    return nil
}

/// The note's first line with text, without Markdown markers: a notification's body.
func firstPlainLine(_ body: String) -> String {
    for line in body.split(whereSeparator: \.isNewline) {
        var s = String(line)
        s = s.replacing(#/!\[[^\]]*\]\([^)]*\)/#, with: "")                 // images
        s = s.replacing(#/\[([^\]]*)\]\([^)]*\)/#) { String($0.output.1) }   // links keep their text
        s = s.replacing(#/^\s*(?:#{1,6}\s+|>\s*|[-*+]\s+(?:\[[ xX]\]\s+)?|\d+[.)]\s+)*/#, with: "")
        s = s.replacing(#/\*\*|__|~~|`/#, with: "")
        s = s.trimmingCharacters(in: .whitespaces)
        if !s.isEmpty { return s }
    }
    return ""
}
