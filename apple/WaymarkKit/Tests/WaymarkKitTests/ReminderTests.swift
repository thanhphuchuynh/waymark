import Foundation
import Testing
@testable import WaymarkKit

/// A library on a temp vault with a fake notification center, started like the apps do.
@MainActor
private func reminderLibrary(_ center: FakeNotificationCenter = FakeNotificationCenter(auth: .allowed),
                             dir: URL = tempVault(), defaults: UserDefaults? = nil) async -> Library {
    let lib = Library(defaults: defaults ?? UserDefaults(suiteName: "waymark-test-\(UUID().uuidString)")!, notifications: center)
    lib.reminders.start()
    await lib.open(dataDir: dir, keychain: false)
    return lib
}

@MainActor
private func note(_ lib: Library, _ title: String) async throws -> String {
    let id = try await lib.run { s in
        let m = try s.createNote(notebookId: nil)
        _ = try s.setTitle(id: m.id, title: title)
        return m.id
    }
    await lib.refresh()
    return id
}

/// The soonest pending request for a note.
private func req(_ center: FakeNotificationCenter, _ noteId: String) -> ReminderRequest? {
    center.requests.values.filter { $0.noteId == noteId }.min { $0.fireAt < $1.fireAt }
}

private func reqs(_ center: FakeNotificationCenter, _ noteId: String) -> [ReminderRequest] {
    center.requests.values.filter { $0.noteId == noteId }.sorted { $0.fireAt < $1.fireAt }
}

@MainActor
private func summary(_ lib: Library, _ id: String) -> NoteSummary? { lib.allNotes.first { $0.meta.id == id } }

/// A whole minute, `minutes` from now (reminders are stored to the minute).
private func minutes(_ minutes: Double) -> Date {
    let t = Date.now.addingTimeInterval(minutes * 60).timeIntervalSince1970
    return Date(timeIntervalSince1970: (t / 60).rounded(.down) * 60)
}

private func date(_ s: String, _ zone: String = "UTC") -> Date {
    let f = DateFormatter()
    f.locale = Locale(identifier: "en_US_POSIX")
    f.dateFormat = "yyyy-MM-dd HH:mm"
    f.timeZone = TimeZone(identifier: zone)
    return f.date(from: s)!
}

@MainActor @Suite struct ReminderTests {
    @Test func reconcileSchedulesOnePerNote() async throws {
        let center = FakeNotificationCenter(auth: .allowed)
        let lib = await reminderLibrary(center)
        let a = try await note(lib, "Call the bank")
        let b = try await note(lib, "")
        await lib.setReminder(id: a, at: minutes(60), repeat: .weekly, message: nil)
        await lib.setReminder(id: a, at: minutes(90), repeat: .weekly, message: nil)   // replaces it
        await lib.setReminder(id: b, at: minutes(120), repeat: .none, message: "Bring the forms")
        #expect(Set(center.requests.values.map(\.noteId)) == [a, b])
        let ra = try #require(req(center, a))
        #expect(ra.fireAt == minutes(90) && ra.title == "Call the bank" && ra.subtitle == "Inbox · every week")
        #expect(ra.key == summary(lib, a)?.reminder?.nextKey)
        let rb = try #require(req(center, b))
        #expect(rb.title == "Untitled" && rb.subtitle == "Inbox" && rb.body == "Bring the forms")
        // Nothing changed: nothing is added again.
        let before = center.added.count
        await lib.refresh()
        #expect(center.added.count == before)
    }

    /// Every copy of the app has the same notifications: trying it on another folder leaves the
    /// person's alone.
    @Test func onlyTheSharedNotesFolderSchedules() async throws {
        let runs: [([String], [String: String], Bool)] = [
            (["Waymark", "--data-dir", "/tmp/x"], [:], false),
            (["Waymark"], ["WAYMARK_DATA_DIR": "/tmp/y"], false),
            (["Waymark"], [:], true),
        ]
        for (arguments, environment, shared) in runs {
            let center = FakeNotificationCenter(auth: .allowed)
            try await center.add(ReminderRequest(id: "reminder.old.key", noteId: "old", key: "key", fireAt: minutes(60),
                                                 title: "", subtitle: "", body: ""))
            let lib = Library(defaults: suite(), notifications: center)
            lib.reminders.start(arguments: arguments, environment: environment)
            await lib.open(dataDir: tempVault(), keychain: false)
            let id = try await note(lib, "Trying")
            await lib.setReminder(id: id, at: minutes(90), repeat: .none, message: nil)
            await lib.reminders.summarizeMissed()
            #expect(center.requests.values.map(\.noteId) == [shared ? id : "old"], "\(arguments) \(environment)")
            #expect(lib.notificationsOff == false)
        }
    }

    @Test func repeatingSchedulesItsNextEight() async throws {
        let center = FakeNotificationCenter(auth: .allowed)
        let lib = await reminderLibrary(center)
        let id = try await note(lib, "Weekly"), at = minutes(60)   // once: in a whole run a minute ends before the check
        await lib.setReminder(id: id, at: at, repeat: .weekly, message: "Bins")
        let rs = reqs(center, id)
        #expect(rs.count == 8)
        #expect(rs.allSatisfy { $0.id == "reminder.\(id).\($0.key)" && $0.body == "Bins" })
        #expect(Set(rs.map(\.key)).count == 8)
        #expect(rs[0].key == summary(lib, id)?.reminder?.nextKey && rs[0].fireAt == at)
        // Done of the first drops only that one (and the one after the last comes in).
        await lib.markDone(id: id, key: rs[0].key)
        let after = reqs(center, id)
        #expect(after.count == 8 && Array(after.prefix(7)) == Array(rs.dropFirst()))
        // Snooze moves the next one only.
        let until = minutes(30)
        await lib.snooze(id: id, until: until)
        let snoozed = reqs(center, id)
        #expect(snoozed.count == 8 && snoozed[0].key == rs[1].key && snoozed[0].fireAt == until)
        #expect(Array(snoozed.dropFirst()) == Array(after.dropFirst()))
        // Removing it clears every one.
        await lib.clearReminder(id: id)
        #expect(center.requests.isEmpty)
    }

    @Test func dailyRemindersShareTheSixty() async throws {
        let center = FakeNotificationCenter(auth: .allowed)
        let lib = await reminderLibrary(center)
        let zone = TimeZone.current
        let ids = try await lib.run { s in
            try (0..<9).map { i in
                let m = try s.createNote(notebookId: nil)
                _ = try s.setReminder(id: m.id, at: localTime(minutes(60 + Double(i)), in: zone), zone: zone.identifier, repeat: .daily, message: nil)
                return m.id
            }
        }
        await lib.refresh()
        #expect(center.requests.count == 60)
        // The soonest 60: six days of all nine, then the first six of the seventh day.
        #expect(ids.map { reqs(center, $0).count } == [7, 7, 7, 7, 7, 7, 6, 6, 6])
    }

    @Test func oldStyleRequestIsReplaced() async throws {
        let center = FakeNotificationCenter(auth: .allowed)
        let lib = await reminderLibrary(center)
        let id = try await note(lib, "From an older build")
        await lib.setReminder(id: id, at: minutes(60), repeat: .none, message: nil)
        let r = try #require(req(center, id))
        try await center.add(ReminderRequest(id: "reminder.\(id)", noteId: id, key: r.key, fireAt: r.fireAt, title: "", subtitle: "", body: ""))
        await lib.reminders.summarizeMissed()   // a forced pass, as at launch
        #expect(Set(center.requests.keys) == [r.id])
    }

    @Test func messageLimitCountsScalars() {
        let family = "👩‍👩‍👧"   // one character, five scalars
        let long = String(repeating: family, count: 50)
        let cut = ReminderForm.limited(long)
        #expect(cut == String(repeating: family, count: 40))
        #expect(cut.unicodeScalars.count == ReminderForm.messageLimit)
        #expect(ReminderForm.limited("short") == "short")
    }

    @Test func bodyFallsBackToTheFirstLine() {
        #expect(firstPlainLine("\n\n## **Part 4** of [ETS](https://x.y)\nmore") == "Part 4 of ETS")
        #expect(firstPlainLine("![](wm-img://abc)\n- [ ] buy `milk`") == "buy milk")
    }

    @Test func onlySixtySoonestAreScheduled() async throws {
        let center = FakeNotificationCenter(auth: .allowed)
        let lib = await reminderLibrary(center)
        let zone = TimeZone.current
        let ids = try await lib.run { s in
            try (0..<61).map { i in
                let m = try s.createNote(notebookId: nil)
                _ = try s.setReminder(id: m.id, at: localTime(minutes(60 + Double(i)), in: zone), zone: zone.identifier, repeat: .none, message: nil)
                return m.id
            }
        }
        await lib.refresh()
        #expect(center.requests.count == 60)
        #expect(req(center, ids[60]) == nil)
        let key = try #require(summary(lib, ids[0])?.reminder?.nextKey)
        await lib.markDone(id: ids[0], key: key)
        #expect(center.requests.count == 60)
        #expect(req(center, ids[0]) == nil)
        #expect(req(center, ids[60]) != nil)
    }

    @Test func trashingRemovesPendingAndDelivered() async throws {
        let center = FakeNotificationCenter(auth: .allowed)
        let lib = await reminderLibrary(center)
        let id = try await note(lib, "Trash me")
        await lib.setReminder(id: id, at: minutes(30), repeat: .daily, message: nil)
        let r = try #require(req(center, id))
        center.deliver(Scheduled(id: r.id, noteId: id, key: r.key))
        _ = try await lib.run { try $0.trashNote(id: id) }
        await lib.refresh()
        #expect(center.requests.isEmpty)
        #expect(center.deliveredIds.isEmpty)
    }

    @Test func doneElsewhereRemovesDeliveredBanner() async throws {
        let center = FakeNotificationCenter(auth: .allowed)
        let lib = await reminderLibrary(center)
        let id = try await note(lib, "Due now")
        await lib.setReminder(id: id, at: minutes(-5), repeat: .none, message: nil)
        let key = try #require(summary(lib, id)?.reminder?.dueKey)
        center.deliver(Scheduled(id: "reminder.\(id)", noteId: id, key: key))
        await lib.refresh()
        #expect(center.deliveredIds == ["reminder.\(id)"])   // still due: the banner stays
        // Another device's Done arrives through the session.
        _ = try await lib.run { try $0.markReminderDone(id: id, key: key) }
        await lib.refresh()
        #expect(center.deliveredIds.isEmpty)
    }

    @Test func overdueIsNotRescheduled() async throws {
        let center = FakeNotificationCenter(auth: .allowed)
        let lib = await reminderLibrary(center)
        let once = try await note(lib, "Once")
        await lib.setReminder(id: once, at: minutes(-24 * 60), repeat: .none, message: nil)
        #expect(summary(lib, once)?.reminder?.bucket == .overdue)
        #expect(req(center, once) == nil)
        // A repeating one set in the past starts clean: the past occurrence counts as Done.
        let id = try await note(lib, "Weekly")
        await lib.setReminder(id: id, at: minutes(-24 * 60), repeat: .weekly, message: nil)
        let v = try #require(summary(lib, id)?.reminder)
        #expect(v.bucket != .overdue && v.dueKey == nil && v.missed == 0)
        let r = try #require(req(center, id))
        #expect(r.key == v.nextKey)
        #expect(r.fireAt == minutes(6 * 24 * 60) || abs(r.fireAt.timeIntervalSince(minutes(6 * 24 * 60))) <= 3600)   // DST may shift an hour
        #expect(r.fireAt > .now)
    }

    @Test func summaryOnlyOncePerOccurrence() async throws {
        let dir = tempVault()
        let defaults = UserDefaults(suiteName: "waymark-test-\(UUID().uuidString)")!
        let first = FakeNotificationCenter(auth: .allowed)
        var lib: Library? = await reminderLibrary(first, dir: dir, defaults: defaults)
        let a = try await note(lib!, "A")
        let b = try await note(lib!, "B")
        await lib!.setReminder(id: a, at: minutes(-10), repeat: .none, message: nil)
        await lib!.setReminder(id: b, at: minutes(-20), repeat: .none, message: nil)
        await lib!.reminders.summarizeMissed()
        #expect(first.added.filter { $0.id == "reminders.overdue" }.map(\.title) == ["2 reminders are overdue"])
        lib!.shutdown()
        lib = nil

        let second = FakeNotificationCenter(auth: .allowed)
        let again = await reminderLibrary(second, dir: dir, defaults: defaults)
        #expect(again.phase != .vaultInUse)
        await again.reminders.summarizeMissed()
        #expect(second.added.allSatisfy { $0.id != "reminders.overdue" })
        // A new missed occurrence is summed up on its own.
        let c = try await note(again, "C")
        await again.setReminder(id: c, at: minutes(-1), repeat: .none, message: nil)
        await again.reminders.summarizeMissed()
        #expect(second.added.filter { $0.id == "reminders.overdue" }.map(\.title) == ["1 reminder is overdue"])
    }

    @Test func permissionAskedOnFirstSetOnly() async throws {
        let center = FakeNotificationCenter(auth: .notDetermined)
        let lib = await reminderLibrary(center)
        let id = try await note(lib, "Ask")
        await lib.refresh()
        await lib.reminders.reconcile()
        await lib.reminders.summarizeMissed()
        #expect(center.asked == 0)
        await lib.setReminder(id: id, at: minutes(60), repeat: .none, message: nil)
        #expect(center.asked == 1)
        await lib.setReminder(id: id, at: minutes(70), repeat: .none, message: nil)
        #expect(center.asked == 1)
        #expect(!lib.notificationsOff)
    }

    @Test func deniedPermissionKeepsList() async throws {
        let center = FakeNotificationCenter(auth: .notDetermined, grants: false)
        let lib = await reminderLibrary(center)
        let id = try await note(lib, "Still listed")
        await lib.setReminder(id: id, at: minutes(3 * 24 * 60), repeat: .none, message: nil)
        #expect(lib.notificationsOff)
        #expect(lib.reminderGroups().map(\.0) == [.upcoming])
        #expect(lib.reminderGroups().first?.1.map(\.meta.id) == [id])
        let b = Browser(library: lib, defaults: UserDefaults(suiteName: "waymark-test-\(UUID().uuidString)")!)
        await b.select(.reminders)
        #expect(b.visibleNotes.map(\.meta.id) == [id])
    }

    @Test func actionsCallTheCore() async throws {
        let center = FakeNotificationCenter(auth: .allowed)
        let lib = await reminderLibrary(center)
        let id = try await note(lib, "Act")
        func due() async throws -> String {
            await lib.setReminder(id: id, at: minutes(-2), repeat: .none, message: nil)
            return try #require(summary(lib, id)?.reminder?.dueKey)
        }
        func nextAt() -> Date? { summary(lib, id)?.reminder?.nextAt.map { Date(timeIntervalSince1970: Double($0) / 1000) } }

        await center.respond(.done, noteId: id, key: try await due())   // through the center's delegate path
        #expect(summary(lib, id)?.reminder == nil)

        await lib.reminders.handle(.snooze10, noteId: id, key: try await due())
        #expect(abs((nextAt() ?? .distantPast).timeIntervalSince(.now.addingTimeInterval(600))) < 30)
        #expect(summary(lib, id)?.reminder?.bucket != .overdue)

        await lib.reminders.handle(.snooze60, noteId: id, key: try await due())
        #expect(abs((nextAt() ?? .distantPast).timeIntervalSince(.now.addingTimeInterval(3600))) < 30)

        await lib.reminders.handle(.tomorrow9, noteId: id, key: try await due())
        let cal = Calendar.current
        let nine = cal.date(bySettingHour: 9, minute: 0, second: 0, of: cal.date(byAdding: .day, value: 1, to: .now)!)!
        #expect(nextAt().map { abs($0.timeIntervalSince(nine)) < 1 } == true)

        await lib.reminders.handle(.open, noteId: id, key: "")
        #expect(lib.openRequest == id)
        await lib.reminders.handle(.open, noteId: "", key: "")
        #expect(lib.openReminders)
    }

    @Test func quickChoicesAt() {
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = TimeZone(identifier: "Europe/Berlin")!
        func at(_ s: String) -> [Date] { quickChoices(now: date(s, "Europe/Berlin"), calendar: cal).map(\.date) }
        // 2026-12-22 is a Tuesday.
        #expect(quickChoices(now: date("2026-12-22 10:00", "Europe/Berlin"), calendar: cal).map(\.label)
                == ["Later today", "Tomorrow", "This weekend", "Next week"])
        #expect(at("2026-12-22 10:00") == ["2026-12-22 18:00", "2026-12-23 09:00", "2026-12-26 09:00", "2026-12-28 09:00"].map { date($0, "Europe/Berlin") })
        #expect(at("2026-12-22 16:00") == ["2026-12-22 19:00", "2026-12-23 09:00", "2026-12-26 09:00", "2026-12-28 09:00"].map { date($0, "Europe/Berlin") })
        #expect(at("2026-12-26 08:00") == ["2026-12-26 18:00", "2026-12-27 09:00", "2026-12-26 09:00", "2026-12-28 09:00"].map { date($0, "Europe/Berlin") })
        #expect(at("2026-12-27 20:00") == ["2026-12-27 23:00", "2026-12-28 09:00", "2027-01-02 09:00", "2026-12-28 09:00"].map { date($0, "Europe/Berlin") })
    }

    @Test func chipLabelAndTone() {
        let gb = Locale(identifier: "en_GB")
        let berlin = TimeZone(identifier: "Europe/Berlin")!
        // 26 Dec 2025 is a Friday.
        let r = Reminder(gen: "g", at: "2025-12-26T18:00", zone: "Europe/Berlin", repeat: .weekly, message: nil, fromDue: false)
        let at = Int64(date("2025-12-26 18:00", "Europe/Berlin").timeIntervalSince1970 * 1000)
        let v = ReminderView(dueAt: nil, dueKey: nil, nextAt: at, nextKey: "g/2025-12-26T18:00", missed: 0, bucket: .today)
        let now = date("2025-12-26 10:00", "Europe/Berlin")
        #expect(reminderLabel(v, r, now: now, locale: gb, zone: berlin) == "Fri 26 Dec, 18:00 · every week")
        #expect(reminderLabel(v, r, now: now, locale: gb, zone: TimeZone(identifier: "America/New_York")!) == "Fri 26 Dec, 12:00 · every week")
        var missed = v
        missed.missed = 3
        #expect(reminderLabel(missed, r, now: now, locale: gb, zone: berlin) == "Fri 26 Dec, 18:00 · every week · missed 3 times")
        #expect(chipTone(v) == .today)
        missed.bucket = .overdue
        #expect(chipTone(missed) == .overdue)
        missed.bucket = .upcoming
        #expect(chipTone(missed) == .plain)
        #expect([Repeat.none, .daily, .weekdays, .weekly, .monthly, .yearly].map(repeatLabel)
                == [nil, "every day", "every weekday", "every week", "every month", "every year"])
    }

    @Test func dueSectionsAndSort() {
        func n(_ id: String, due: String?, _ b: DueBucket?, updated: Int64, status: NoteStatus? = .active) -> NoteSummary {
            NoteSummary(meta: NoteMeta(id: id, title: id, notebookId: nil, tags: [], status: status, pinned: false, trashed: false,
                                       createdAt: 0, updatedAt: updated, agent: false, source: nil, due: due, reminder: nil),
                        snippet: "", foundIn: nil, reminder: nil, dueBucket: b)
        }
        let notes = [n("none", due: nil, nil, updated: 9), n("later", due: "2027-03-01", .later, updated: 1),
                     n("over", due: "2026-12-01", .overdue, updated: 1), n("today", due: "2026-12-24", .today, updated: 1),
                     n("week2", due: "2026-12-27", .week, updated: 5), n("week1", due: "2026-12-27", .week, updated: 7)]
        let s = sorted(notes, by: .due)
        #expect(s.map(\.meta.id) == ["over", "today", "week1", "week2", "later", "none"])
        let sections = dueSections(s)
        #expect(sections.map(\.0) == [.overdue, .today, .week, .later, nil])
        #expect(sections.map { dueGroupTitle($0.0) } == ["Overdue", "Today", "This week", "Later", "No due date"])
        #expect(sections[2].1.map(\.meta.id) == ["week1", "week2"])
        #expect(dueTone(notes[2]) == .overdue && dueTone(notes[3]) == .today && dueTone(notes[1]) == .plain)
        #expect(dueTone(n("x", due: "2026-12-01", .overdue, updated: 0, status: .completed)) == .plain)
        #expect(dueTone(n("x", due: "2026-12-01", .overdue, updated: 0, status: .dropped)) == .plain)
    }

    @Test func metaChangesInReview() async throws {
        let dir = tempVault(); let lib = await openLibrary(dir); let b = Browser(library: lib)
        await b.createNote()
        let id = try #require(b.selectedNoteId)
        try await Task.sleep(for: .milliseconds(400))
        _ = try await agentCall(dir, agent: "Claude Code", tool: "set_due", args: ["id": id, "date": "2026-12-26", "remind": false])
        _ = try await agentCall(dir, agent: "Claude Code", tool: "set_reminder", args: ["id": id, "at": "2025-12-26T18:00+01:00"])
        lib.listener.noteChanged(id: id, source: .agent)
        try await Task.sleep(for: .milliseconds(300))
        let r = try #require(b.agentReview)
        let gb = Locale(identifier: "en_GB"), berlin = TimeZone(identifier: "Europe/Berlin")!
        let now = date("2025-12-01 10:00")
        let lines = Set(r.metaChanges.map { metaChangeLine($0, now: now, locale: gb, zone: berlin) })
        #expect(lines == ["Set a reminder: Fri 26 Dec, 18:00", "Set the due date: Sat, 26 Dec 2026"])
        #expect(metaChangeLine(.reminderRemoved) == "Removed the reminder")
        #expect(metaChangeLine(.dueRemoved) == "Removed the due date")
        #expect(metaChangeLine(.dueSet("2025-12-26"), now: now, locale: gb) == "Set the due date: Fri 26 Dec")
    }

    // MARK: Review fixes

    @Test func triggerUsesReminderZone() async throws {
        let center = FakeNotificationCenter(auth: .allowed)
        let lib = await reminderLibrary(center)
        let id = try await note(lib, "Berlin")
        let year = Calendar.current.component(.year, from: .now) + 1
        _ = try await lib.run { try $0.setReminder(id: id, at: "\(year)-03-06T18:00", zone: "Europe/Berlin", repeat: .weekly, message: nil) }
        await lib.refresh()
        let r = try #require(req(center, id))
        #expect(r.zone.identifier == "Europe/Berlin")
        let parts = triggerComponents(r.fireAt, zone: r.zone)
        #expect(parts.timeZone?.identifier == "Europe/Berlin" && parts.hour == 18)
        // Read in New York (after travel), the components still name the same instant.
        var ny = Calendar(identifier: .gregorian)
        ny.timeZone = TimeZone(identifier: "America/New_York")!
        #expect(ny.date(from: parts) == r.fireAt)
        #expect(r.fireAt == date("\(year)-03-06 18:00", "Europe/Berlin"))
    }

    @Test func noAddsWithoutAuthorization() async throws {
        let center = FakeNotificationCenter(auth: .notDetermined)
        let lib = await reminderLibrary(center)
        let id = try await note(lib, "Synced from the iPhone")
        let zone = TimeZone.current
        _ = try await lib.run { try $0.setReminder(id: id, at: localTime(minutes(60), in: zone), zone: zone.identifier, repeat: .none, message: nil) }
        await lib.refresh()
        await lib.refresh()
        await lib.reminders.summarizeMissed()
        #expect(center.added.isEmpty && center.asked == 0)
        #expect(lib.lastError == nil && !lib.notificationsOff)

        let denied = FakeNotificationCenter(auth: .denied)
        let off = await reminderLibrary(denied)
        let other = try await note(off, "Off")
        _ = try await off.run { try $0.setReminder(id: other, at: localTime(minutes(60), in: zone), zone: zone.identifier, repeat: .none, message: nil) }
        await off.refresh()
        #expect(denied.added.isEmpty && off.notificationsOff && off.lastError == nil)
    }

    @Test func overlappingRefreshesUseLatest() async throws {
        let center = FakeNotificationCenter(auth: .allowed)
        let lib = await reminderLibrary(center)
        let id = try await note(lib, "Trashed meanwhile")
        let zone = TimeZone.current
        _ = try await lib.run { try $0.setReminder(id: id, at: localTime(minutes(60), in: zone), zone: zone.identifier, repeat: .none, message: nil) }
        center.delayNextPending(.milliseconds(300))
        let first = Task { await lib.refresh() }   // its pass waits on the center
        try await Task.sleep(for: .milliseconds(100))
        _ = try await lib.run { try $0.trashNote(id: id) }
        await lib.refresh()
        await first.value
        #expect(center.requests.isEmpty)
        #expect(center.added.isEmpty)
        // Nothing changed since: a refresh doesn't reach the center at all.
        let calls = center.calls
        await lib.refresh()
        #expect(center.calls == calls)
    }

    @Test func pastFireAtIsNotScheduled() async throws {
        let center = FakeNotificationCenter(auth: .allowed)
        let lib = await reminderLibrary(center)
        let zone = TimeZone.current
        // It fired, the OS took it off the pending list, and a pass runs before the vault moves on.
        let fired = try await note(lib, "Just fired")
        await lib.setReminder(id: fired, at: minutes(30), repeat: .none, message: nil)
        center.fire(try #require(req(center, fired)).id)
        await lib.reminders.summarizeMissed()
        #expect(req(center, fired) == nil)
        #expect(center.added.filter { $0.noteId == fired }.count == 1)
        // Its time passed while a pass was on the way.
        let late = try await note(lib, "Late")
        lib.reminders.now = { .now.addingTimeInterval(2 * 3600) }
        _ = try await lib.run { try $0.setReminder(id: late, at: localTime(minutes(60), in: zone), zone: zone.identifier, repeat: .none, message: nil) }
        await lib.refresh()
        #expect(center.added.allSatisfy { $0.noteId != late })
    }

    @Test func snoozeElsewhereMovesTheRequest() async throws {
        let center = FakeNotificationCenter(auth: .allowed)
        let lib = await reminderLibrary(center)
        let id = try await note(lib, "Snoozed on the iPhone")
        await lib.setReminder(id: id, at: minutes(60), repeat: .none, message: nil)
        let until = minutes(120)
        _ = try await lib.run { try $0.snoozeReminder(id: id, untilMs: Int64(until.timeIntervalSince1970 * 1000)) }
        await lib.refresh()
        #expect(req(center, id)?.fireAt == until)
    }

    @Test func snoozeOfDeliveredReminderIsScheduled() async throws {
        let center = FakeNotificationCenter(auth: .allowed)
        let lib = await reminderLibrary(center)
        let id = try await note(lib, "Fired, then snoozed")
        await lib.setReminder(id: id, at: minutes(30), repeat: .none, message: nil)
        center.fire(try #require(req(center, id)).id)   // the banner is showing
        let until = minutes(90)
        _ = try await lib.run { try $0.snoozeReminder(id: id, untilMs: Int64(until.timeIntervalSince1970 * 1000)) }
        await lib.refresh()
        #expect(req(center, id)?.fireAt == until)
    }

    @Test func reconcileDuringFinishRuns() async throws {
        let center = FakeNotificationCenter(auth: .allowed)
        let lib = await reminderLibrary(center)
        let id = try await note(lib, "Trashed as the pass ends")
        let zone = TimeZone.current
        _ = try await lib.run { try $0.setReminder(id: id, at: localTime(minutes(60), in: zone), zone: zone.identifier, repeat: .none, message: nil) }
        var late: Task<Void, Never>?
        lib.reminders.afterPasses = {
            lib.reminders.afterPasses = nil
            _ = try? await lib.run { try $0.trashNote(id: id) }
            late = Task { await lib.refresh() }   // arrives while the pass is finishing
            try? await Task.sleep(for: .milliseconds(200))
        }
        await lib.refresh()
        await late?.value
        #expect(req(center, id) == nil)
    }

    // MARK: Mac app

    private static let made = Reminder(gen: "g", at: "2026-12-26T09:00", zone: "UTC", repeat: .none, message: nil, fromDue: true)
    private static let hand = Reminder(gen: "h", at: "2026-12-26T18:00", zone: "UTC", repeat: .none, message: nil, fromDue: false)

    @Test func dueFormStartsFromSavedChoice() {
        // A due date: whether a reminder made from it exists.
        #expect(DueForm.toggleStartsOn(due: "2026-12-26", reminder: Self.made))
        #expect(!DueForm.toggleStartsOn(due: "2026-12-26", reminder: nil))   // saved with the toggle off
        #expect(!DueForm.toggleStartsOn(due: "2026-12-26", reminder: Self.hand))
        // No due date: on, unless a hand-set reminder.
        #expect(DueForm.toggleStartsOn(due: nil, reminder: nil))
        #expect(!DueForm.toggleStartsOn(due: nil, reminder: Self.hand))
    }

    @Test func untouchedToggleOnExistingDueSendsNil() async throws {
        let due = "2026-12-26"
        for r in [Self.made, Self.hand, nil] as [Reminder?] {
            let start = DueForm.toggleStartsOn(due: due, reminder: r)
            #expect(DueForm.remindChoice(toggle: start, due: due, reminder: r) == nil)
            #expect(DueForm.remindChoice(toggle: !start, due: due, reminder: r) == !start)
        }

        // Re-saving unchanged keeps the reminder made from the due date, and its Done.
        let center = FakeNotificationCenter(auth: .allowed)
        let lib = await reminderLibrary(center)
        let id = try await note(lib, "Due yesterday")
        let yesterday = Calendar.current.dateComponents([.year, .month, .day], from: .now.addingTimeInterval(-86400))
        await lib.setDue(id: id, date: yesterday, remind: true)
        let key = try #require(summary(lib, id)?.reminder?.dueKey)
        await lib.markDone(id: id, key: key)
        let m = try #require(summary(lib, id)?.meta)
        let r = try #require(m.reminder)
        let start = DueForm.toggleStartsOn(due: m.due, reminder: r)
        await lib.setDue(id: id, date: yesterday, remind: DueForm.remindChoice(toggle: start, due: m.due, reminder: r))
        #expect(summary(lib, id)?.reminder == nil)
        #expect(summary(lib, id)?.meta.reminder?.gen == r.gen)

        // A due date saved with the toggle off stays without a reminder.
        let off = try await note(lib, "Due, no reminder")
        await lib.setDue(id: off, date: yesterday, remind: false)
        let mo = try #require(summary(lib, off)?.meta)
        let so = DueForm.toggleStartsOn(due: mo.due, reminder: mo.reminder)
        await lib.setDue(id: off, date: yesterday, remind: DueForm.remindChoice(toggle: so, due: mo.due, reminder: mo.reminder))
        #expect(summary(lib, off)?.meta.reminder == nil)
    }

    @Test func newDueWithToggleOnCreatesReminder() async throws {
        #expect(DueForm.remindChoice(toggle: true, due: nil, reminder: nil) == true)
        #expect(DueForm.remindChoice(toggle: false, due: nil, reminder: Self.hand) == false)   // a no-op for a hand-set one
        let center = FakeNotificationCenter(auth: .allowed)
        let lib = await reminderLibrary(center)
        let id = try await note(lib, "New due date")
        let tomorrow = Calendar.current.dateComponents([.year, .month, .day], from: .now.addingTimeInterval(86400))
        let start = DueForm.toggleStartsOn(due: nil, reminder: nil)
        await lib.setDue(id: id, date: tomorrow, remind: DueForm.remindChoice(toggle: start, due: nil, reminder: nil))
        let r = try #require(summary(lib, id)?.meta.reminder)
        #expect(r.fromDue && r.at.hasSuffix("T09:00"))
    }

    @Test func actionBeforeTheVaultOpensIsKept() async throws {
        let dir = tempVault()
        var first: Library? = await reminderLibrary(dir: dir)
        let id = try await note(first!, "Done from the banner")
        await first!.setReminder(id: id, at: minutes(-5), repeat: .none, message: nil)
        let key = try #require(summary(first!, id)?.reminder?.dueKey)
        first!.shutdown()
        first = nil

        let center = FakeNotificationCenter(auth: .allowed)
        let lib = Library(defaults: UserDefaults(suiteName: "waymark-test-\(UUID().uuidString)")!, notifications: center)
        lib.reminders.start()
        await center.respond(.done, noteId: id, key: key)   // the app was launched by the button
        await lib.open(dataDir: dir, keychain: false)
        #expect(summary(lib, id) != nil)
        #expect(summary(lib, id)?.reminder == nil)
    }

    /// The phone: a background Done on a killed app opens the vault itself, before the press returns.
    @Test func backgroundActionOpensTheVault() async throws {
        let dir = tempVault()
        var first: Library? = await reminderLibrary(dir: dir)
        let id = try await note(first!, "Done while killed")
        await first!.setReminder(id: id, at: minutes(-5), repeat: .none, message: nil)
        let key = try #require(summary(first!, id)?.reminder?.dueKey)
        first!.shutdown()
        first = nil

        let center = FakeNotificationCenter(auth: .allowed)
        let lib = Library(defaults: UserDefaults(suiteName: "waymark-test-\(UUID().uuidString)")!, notifications: center)
        lib.reminders.openVault = { await lib.open(dataDir: dir, keychain: false) }
        lib.reminders.start()
        await center.respond(.done, noteId: id, key: key)   // nothing else opens the vault
        #expect(summary(lib, id) != nil)
        #expect(summary(lib, id)?.reminder == nil)
    }

    @Test func wakeBeforeTheVaultOpensForgetsNothing() async throws {
        let dir = tempVault()
        let defaults = UserDefaults(suiteName: "waymark-test-\(UUID().uuidString)")!
        var first: Library? = await reminderLibrary(dir: dir, defaults: defaults)
        let id = try await note(first!, "Missed")
        await first!.setReminder(id: id, at: minutes(-5), repeat: .none, message: nil)
        await first!.reminders.summarizeMissed()
        first!.shutdown()
        first = nil

        let center = FakeNotificationCenter(auth: .allowed)
        try await center.add(ReminderRequest(id: "reminder.other", noteId: "other", key: "k", fireAt: minutes(60),
                                             title: "", subtitle: "", body: ""))
        let lib = Library(defaults: defaults, notifications: center)
        lib.reminders.start()
        await lib.reminders.summarizeMissed()   // the Mac woke before the vault opened
        #expect(center.requests["reminder.other"] != nil && center.calls == 0)
        await lib.open(dataDir: dir, keychain: false)
        await lib.reminders.summarizeMissed()
        #expect(center.added.allSatisfy { $0.id != "reminders.overdue" })
    }
}
