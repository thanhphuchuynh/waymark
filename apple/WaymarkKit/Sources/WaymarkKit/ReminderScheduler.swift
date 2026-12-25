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
    /// Made while the note was locked: its body says nothing of the note.
    public var locked: Bool
    public init(id: String, noteId: String, key: String, fireAt: Date? = nil, locked: Bool = false) {
        self.id = id; self.noteId = noteId; self.key = key; self.fireAt = fireAt; self.locked = locked
    }
}

/// One notification. Reminders are `reminder.<noteId>.<occurrence key>`, one per occurrence;
/// the missed summary is `reminders.overdue` with an empty `noteId`.
public struct ReminderRequest: Equatable, Sendable {
    public var id: String
    public var noteId: String
    public var key: String
    public var fireAt: Date
    public var title: String
    public var subtitle: String
    public var body: String
    /// The reminder's zone: the trigger is pinned to it, so it fires at the same instant after travel.
    public var zone: TimeZone = .current
    public var locked = false
}

/// A reminder occurrence's request id. Older builds used `reminder.<noteId>`: any id with the
/// `reminder.` prefix is cleaned up by `noteId` and `key`, so those go too.
func reminderRequestId(_ noteId: String, _ key: String) -> String { "reminder.\(noteId).\(key)" }

/// A trigger's date, pinned to `zone`: one absolute instant, whatever zone the device is in later.
func triggerComponents(_ fireAt: Date, zone: TimeZone) -> DateComponents {
    var cal = Calendar(identifier: .gregorian)
    cal.timeZone = zone
    var parts = cal.dateComponents([.era, .year, .month, .day, .hour, .minute, .second], from: fireAt)
    parts.calendar = cal
    parts.timeZone = zone
    return parts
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
    private let lock = NSLock()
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
                         fireAt: (info["fireAt"] as? Double).map { Date(timeIntervalSince1970: $0) },
                         locked: info["locked"] as? Bool ?? false)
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
        c.userInfo = ["noteId": r.noteId, "key": r.key, "fireAt": r.fireAt.timeIntervalSince1970, "locked": r.locked]
        // Only the summary shows at once. A reminder whose time has passed is the summary's
        // business: a nil trigger would show it again.
        let trigger: UNNotificationTrigger?
        if r.noteId.isEmpty {
            trigger = nil
        } else {
            guard r.fireAt > .now else { return }
            // The OS doesn't repeat it: each of the next occurrences has its own request.
            trigger = UNCalendarNotificationTrigger(dateMatching: triggerComponents(r.fireAt, zone: r.zone), repeats: false)
        }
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
        lock.withLock { self.handler = handler }
        center.delegate = self
    }

    // Banners show while Waymark is in front, too.
    public func userNotificationCenter(_ center: UNUserNotificationCenter, willPresent notification: UNNotification) async -> UNNotificationPresentationOptions {
        [.banner, .list, .sound]
    }

    // Deliberately nonisolated: UN calls this off the main thread, and a @MainActor method here
    // traps in Swift 6's executor check. `handler` hops to the main actor itself.
    public func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse) async {
        let s = Self.scheduled(response.notification.request)
        let id = response.actionIdentifier
        // The app's other notifications (a recording that stopped) aren't reminders.
        guard id != UNNotificationDismissActionIdentifier, s.id.hasPrefix("reminder.") || s.id == summaryId else { return }
        let action = id == UNNotificationDefaultActionIdentifier ? .open : ReminderAction(rawValue: id) ?? .open
        await lock.withLock { handler }?(action, s.noteId, s.key)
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
    private var _delay: Duration?
    private var _calls = 0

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
    /// The OS showed a pending request: it moves to the delivered banners.
    public func fire(_ id: String) {
        locked { if let r = _pending.removeValue(forKey: id) { _delivered.append(Scheduled(id: r.id, noteId: r.noteId, key: r.key, fireAt: r.fireAt, locked: r.locked)) } }
    }
    /// The next `pending()` answers only after `d` (to overlap reconciles in tests).
    public func delayNextPending(_ d: Duration) { locked { _delay = d } }
    /// Calls that would cross to the system's notification service.
    public var calls: Int { locked { _calls } }
    /// Presses a notification button.
    public func respond(_ a: ReminderAction, noteId: String, key: String) async {
        await locked { _handler }?(a, noteId, key)
    }

    public func authorization() async -> NotificationAuth { locked { _calls += 1; return _auth } }
    public func requestAuthorization() async -> Bool {
        locked { _asked += 1; _auth = _grants ? .allowed : .denied; return _grants }
    }
    public func pending() async -> [Scheduled] {
        if let d = locked({ () -> Duration? in _calls += 1; defer { _delay = nil }; return _delay }) { try? await Task.sleep(for: d) }
        return locked { _pending.values.map { Scheduled(id: $0.id, noteId: $0.noteId, key: $0.key, fireAt: $0.fireAt, locked: $0.locked) } }
    }
    public func delivered() async -> [Scheduled] { locked { _calls += 1; return _delivered } }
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
    /// Occurrences scheduled ahead per note, so a repeating reminder keeps notifying while
    /// Waymark is closed, and one daily reminder can't take all 60.
    static let perNote = 8

    init(center: any NotificationCenterClient, defaults: UserDefaults) {
        self.center = center
        self.defaults = defaults
    }

    /// `start`, but only for the notes folder every copy of the app shares, as they share its
    /// notifications: with `--data-dir`, trying the app would replace the person's reminders.
    public func start(arguments: [String], environment: [String: String]) {
        if resolveDataDir(arguments: arguments, environment: environment).keychain { start() }
    }

    /// Becomes the center's delegate and registers the buttons. Both apps call it at launch.
    public func start() {
        guard !started else { return }
        started = true
        center.registerCategories()
        center.listen { [weak self] a, id, key in await self?.handle(a, noteId: id, key: key) }
    }

    /// Schedules the 60 soonest occurrences (at most 8 per note), drops the rest, and takes
    /// down banners for occurrences that no longer apply (Done elsewhere, trashed, edited).
    /// One pass at a time: a call during a pass waits for one more pass over the newest notes.
    public func reconcile() async {
        guard started, let lib = library, lib.isOpen else { return }
        // Typing refreshes with no reminder change don't restart the pass under way.
        if running == nil || force || marks(live(lib)) != passMarks { dirty = true }
        if let running { await running.value; return }
        let t = Task { @MainActor in
            repeat {
                while dirty {
                    dirty = false
                    await pass()
                }
                await afterPasses?()
            } while dirty
            // In the same job that saw `dirty` false: a later call starts a new task.
            running = nil
        }
        running = t
        await t.value
    }

    /// What the scheduled set depends on; a pass with nothing changed skips the center.
    private struct Mark: Equatable { var id: String, nextAt: Int64?, nextKey: String?, dueKey: String?, locked: Bool }
    private var lastMarks: [Mark]?
    /// The marks the pass under way started from.
    private var passMarks: [Mark]?
    /// The next pass asks the center even if no reminder changed (launch, wake, permission).
    private var force = false
    private var running: Task<Void, Never>?
    private var dirty = false
    /// Runs as the passes finish; tests use it to call in at that moment.
    var afterPasses: (@MainActor () async -> Void)?
    /// The time now; tests move it.
    var now: @MainActor () -> Date = { .now }

    private func marks(_ live: [NoteSummary]) -> [Mark] {
        live.map { Mark(id: $0.meta.id, nextAt: $0.reminder?.nextAt, nextKey: $0.reminder?.nextKey, dueKey: $0.reminder?.dueKey, locked: $0.meta.locked) }
            .sorted { $0.id < $1.id }
    }

    private func live(_ lib: Library) -> [NoteSummary] { lib.allNotes.filter { !$0.meta.trashed && $0.reminder != nil } }

    private func pass() async {
        guard let lib = library else { return }
        let seen = marks(live(lib))
        passMarks = seen
        if !force && seen == lastMarks { return }
        force = false
        let auth = await center.authorization()
        lib.notificationsOff = auth == .denied
        // Nothing can be scheduled: wait for `ensurePermission` or `summarizeMissed` to look again.
        guard auth == .allowed else { lastMarks = seen; return }
        let pending = await center.pending().filter { $0.id.hasPrefix("reminder.") }
        let delivered = await center.delivered().filter { $0.id.hasPrefix("reminder.") }
        if dirty { return }   // newer notes arrived meanwhile: the next pass uses them
        let upcoming: [UpcomingReminder]
        do {
            let (limit, perNote) = (UInt32(Self.limit), UInt32(Self.perNote))
            upcoming = try await lib.run { try $0.upcomingReminders(limit: limit, perNote: perNote) }
        } catch { lib.report(error); return }
        if dirty { return }
        // Read after the center's answers, so the pass works on the newest notes.
        let notes = live(lib)
        let byNote = Dictionary(notes.map { ($0.meta.id, $0) }, uniquingKeysWith: { a, _ in a })
        let at = now()
        // A banner blocks only its own occurrence at its own time: a snooze of it keeps the key.
        func mark(_ id: String, _ key: String, _ at: Date?) -> String { "\(id)|\(key)|\(Int((at ?? .distantPast).timeIntervalSince1970))" }
        let shown = Set(delivered.map { mark($0.id, $0.key, $0.fireAt) })
        let wanted = upcoming.compactMap { u -> (NoteSummary, Date, String)? in
            byNote[u.noteId].map { ($0, instant(ms: u.atMs), u.key) }
        }
        // Past ones (just fired, or missed) belong to the summary, never to an immediate banner.
        .filter { $0.1 > at && !shown.contains(mark(reminderRequestId($0.0.meta.id, $0.2), $0.2, $0.1)) }

        let byId = Dictionary(pending.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
        var keep = Set<String>()
        var failed = false
        var made: [String: ReminderRequest] = [:]   // one body read per note
        for (n, fireAt, key) in wanted {
            let id = reminderRequestId(n.meta.id, key)
            keep.insert(id)
            if let p = byId[id], p.key == key, p.locked == n.meta.locked, let f = p.fireAt, abs(f.timeIntervalSince(fireAt)) < 1 { continue }
            var r: ReminderRequest
            if let m = made[n.meta.id] { r = m } else {
                r = await request(n, lib)
                if dirty { return }   // superseded while reading the body
                made[n.meta.id] = r
            }
            r.id = id; r.key = key; r.fireAt = fireAt
            do { try await center.add(r) } catch { lib.report(error); failed = true }
        }
        let stale = pending.map(\.id).filter { !keep.contains($0) }
        let current = Dictionary(notes.map { ($0.meta.id, Set([$0.reminder?.dueKey, $0.reminder?.nextKey].compactMap { $0 })) },
                                 uniquingKeysWith: { a, _ in a })
        // A banner from before the note was locked may show its words.
        let gone = delivered.filter { !(current[$0.noteId]?.contains($0.key) ?? false) || (byNote[$0.noteId]?.meta.locked == true && !$0.locked) }.map(\.id)
        if !stale.isEmpty || !gone.isEmpty { await center.remove(pending: stale, delivered: gone) }
        // A failed add is tried again on the next pass.
        if !dirty { lastMarks = failed ? nil : marks(notes) }
    }

    /// The note's request, without its occurrence (`id`, `key`, `fireAt`).
    private func request(_ n: NoteSummary, _ lib: Library) async -> ReminderRequest {
        let m = n.meta
        let book = m.notebookId.flatMap { notebookName($0, in: lib.notebooks) } ?? "Inbox"
        var body = m.locked ? "Locked note" : m.reminder?.message ?? ""
        var locked = m.locked
        if body.isEmpty, let note = try? await lib.run({ try $0.note(id: m.id) }) {
            locked = note.meta.locked   // locked since the list was read
            body = locked ? "Locked note" : firstPlainLine(note.body)
        }
        return ReminderRequest(id: "", noteId: m.id, key: "", fireAt: .distantPast,
                               title: m.title.isEmpty ? "Untitled" : m.title,
                               subtitle: [book, m.reminder.flatMap { repeatLabel($0.repeat) }].compactMap { $0 }.joined(separator: " · "),
                               body: body,
                               zone: m.reminder.flatMap { TimeZone(identifier: $0.zone) } ?? .current,
                               locked: locked)
    }

    /// At launch and on wake: one notification for overdue occurrences nobody was shown yet.
    public func summarizeMissed() async {
        guard started, let lib = library, lib.isOpen else { return }   // no notes yet: nothing to sum up, nothing to forget
        // Launch, wake or foreground: look at the center again (permission may have changed).
        force = true
        await reconcile()
        guard await center.authorization() == .allowed else { return }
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
        force = true   // allowed now: schedule what's there
        return ok
    }

    /// Opens the vault for a button pressed while it's closed (the phone, launched in the background
    /// by Done or Snooze, may build no window to open it). Its open applies the queue.
    public var openVault: (@MainActor () async -> Void)?

    /// Buttons pressed before the vault opened (the press launched the app): applied once it opens.
    private var queued: [(ReminderAction, String, String)] = []

    public func handle(_ action: ReminderAction, noteId: String, key: String) async {
        guard let lib = library else { return }
        guard lib.isOpen else {
            queued.append((action, noteId, key))
            // Waits for it, so the press isn't reported done (and the app suspended) before it's applied.
            await openVault?()
            return
        }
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

    /// The vault is open: what was pressed before it, in order.
    func applyQueued() async {
        while !queued.isEmpty {
            let (a, id, key) = queued.removeFirst()
            await handle(a, noteId: id, key: key)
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
