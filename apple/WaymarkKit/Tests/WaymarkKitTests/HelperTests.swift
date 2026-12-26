import Foundation
import Testing
@testable import WaymarkKit

func meta(_ id: String, book: String? = nil, tags: [String] = [], status: NoteStatus? = nil,
          pinned: Bool = false, trashed: Bool = false, agent: Bool = false,
          title: String? = nil, created: Int64 = 0, updated: Int64 = 0) -> NoteMeta {
    NoteMeta(id: id, title: title ?? id, notebookId: book, tags: tags, status: status, pinned: pinned,
             trashed: trashed, createdAt: created, updatedAt: updated, agent: agent)
}
func summary(_ m: NoteMeta) -> NoteSummary { NoteSummary(meta: m, snippet: "") }

let books = [Notebook(id: "w", name: "Work", children: [
    Notebook(id: "m", name: "waymark", children: []), Notebook(id: "a", name: "api", children: [])])]
let notes = [meta("1", book: "m"), meta("2", book: "m"), meta("3", book: "a"), meta("4", book: "w"),
             meta("5", book: "m", trashed: true), meta("6")].map(summary)

@Test func deleteNotebookCountIncludesChildren() {
    #expect(noteCount(in: "w", books: books, notes: notes) == 4)
    #expect(descendantIds(of: "w", in: books) == ["w", "m", "a"])
}

@Test func inboxIsUnfiledAndAgentsIsMarked() {
    #expect(matches(meta("x"), .inbox, descendants: []))
    #expect(!matches(meta("x", book: "m"), .inbox, descendants: []))
    #expect(matches(meta("x", agent: true), .agents, descendants: []))
    #expect(!matches(meta("x", trashed: true, agent: true), .agents, descendants: []))
    #expect(matches(meta("x", trashed: true), .trash, descendants: []))
    #expect(!matches(meta("x", trashed: true), .allNotes, descendants: []))
    #expect(matches(meta("x", book: "m"), .notebook("w"), descendants: ["w", "m"]))
    #expect(matches(meta("x", tags: ["rust"]), .tag("rust"), descendants: []))
    #expect(matches(meta("x", status: .onHold), .status(.onHold), descendants: []))
}

@Test func sortPutsPinnedFirst() {
    let list = [meta("new", updated: 9), meta("old", pinned: true, updated: 1), meta("mid", updated: 5)].map(summary)
    #expect(sorted(list, by: .edited).map(\.meta.id) == ["old", "new", "mid"])
    let titled = [meta("b", title: "beta"), meta("a", title: "Alpha")].map(summary)
    #expect(sorted(titled, by: .title).map(\.meta.id) == ["a", "b"])
}

@Test func datesFollowTheRule() {
    var cal = Calendar(identifier: .gregorian)
    cal.timeZone = TimeZone(identifier: "UTC")!
    cal.locale = Locale(identifier: "en_GB")
    let now = cal.date(from: DateComponents(year: 2026, month: 12, day: 20, hour: 15))!
    func ms(_ d: Date) -> Int64 { Int64(d.timeIntervalSince1970 * 1000) }
    #expect(noteDate(ms(now.addingTimeInterval(-30)), now: now, calendar: cal) == "Just now")
    #expect(noteDate(ms(now.addingTimeInterval(-240)), now: now, calendar: cal) == "4 min ago")
    #expect(noteDate(ms(now.addingTimeInterval(-3600)), now: now, calendar: cal) == "1 hour ago")
    #expect(noteDate(ms(now.addingTimeInterval(-3 * 3600)), now: now, calendar: cal) == "3 hours ago")
    let tue = cal.date(from: DateComponents(year: 2026, month: 12, day: 15, hour: 9))!
    #expect(noteDate(ms(tue), now: now, calendar: cal) == "Tuesday")
    let nov = cal.date(from: DateComponents(year: 2026, month: 11, day: 2, hour: 9))!
    #expect(noteDate(ms(nov), now: now, calendar: cal) == "2 Nov 2026")
}

@Test func syncLineCopy() {
    // The same lines on both apps, naming the device they run on.
    #if os(iOS)
    let stay = "Notes stay on this iPhone.", safe = "Your notes on this iPhone are safe."
    #else
    let stay = "Notes stay on this Mac.", safe = "Your notes on this Mac are safe."
    #endif
    let now = Date()
    let at = Int64(now.timeIntervalSince1970 * 1000) - 120_000
    let ok = SyncState(folder: "/Users/x/iCloud/Waymark", server: nil, user: nil, locked: false, lastSync: at, error: nil)
    #expect(syncLine(nil, folderExists: true, syncing: false, now: now)
            == SyncLine(title: "Not syncing", detail: stay, tone: .off, action: .setUp))
    #expect(syncLine(SyncState(folder: nil, server: nil, user: nil, locked: false, lastSync: nil, error: nil), folderExists: true, syncing: false, now: now).title == "Not syncing")
    #expect(syncLine(ok, folderExists: true, syncing: true, now: now) == SyncLine(title: "Syncing…", detail: "Waymark", tone: .busy, action: nil))
    #expect(syncLine(ok, folderExists: true, syncing: false, now: now) == SyncLine(title: "Synced 2 min ago", detail: "Waymark", tone: .ok, action: nil))
    var locked = ok; locked.locked = true
    #expect(syncLine(locked, folderExists: true, syncing: false, now: now)
            == SyncLine(title: "Sync is locked", detail: "Enter your passphrase to sync.", tone: .warning, action: .unlock))
    #expect(syncLine(ok, folderExists: false, syncing: false, now: now)
            == SyncLine(title: "Sync folder not found", detail: "Waymark was moved or deleted. \(safe)", tone: .warning, action: .locate))
    var bad = ok; bad.error = "1 file(s) in the sync folder could not be read yet"
    #expect(syncLine(bad, folderExists: true, syncing: false, now: now)
            == SyncLine(title: "1 change file couldn’t be read", detail: "Other changes synced.", tone: .error, action: .details))
    bad.error = "3 file(s) in the sync folder could not be read yet"
    #expect(syncLine(bad, folderExists: true, syncing: false, now: now).title == "3 change files couldn’t be read")
    // The core's text for a damaged note: the round itself worked.
    bad.error = "Couldn't read the note “Plans” on this computer. The rest is synced."
    #if os(iOS)
    let damaged = "Couldn't read the note “Plans” on this iPhone. The rest is synced."
    #else
    let damaged = "Couldn't read the note “Plans” on this Mac. The rest is synced."
    #endif
    #expect(syncLine(bad, folderExists: true, syncing: false, now: now)
            == SyncLine(title: "Not everything is synced", detail: damaged, tone: .error, action: .details))
    // Or for a locked note's plain file that can't be removed.
    bad.error = "Couldn't remove the readable copy of “Plans” on this computer."
    #if os(iOS)
    let left = "Couldn't remove the readable copy of “Plans” on this iPhone."
    #else
    let left = "Couldn't remove the readable copy of “Plans” on this Mac."
    #endif
    #expect(syncLine(bad, folderExists: true, syncing: false, now: now)
            == SyncLine(title: "A readable copy is left", detail: left, tone: .error, action: .details))
    bad.error = "disk full"
    #expect(syncLine(bad, folderExists: true, syncing: false, now: now)
            == SyncLine(title: "Sync failed", detail: "disk full", tone: .error, action: .details))
}

@Test func describeUsesTheErrorsOwnWords() {
    #expect(describe(WaymarkError.VaultInUse) == "Waymark is open in another app.")
    #expect(describe(WaymarkError.Sync(message: "can't reach the server")) == "Can't reach the server")
}

@Test func dataDirPrefersArgumentThenEnvironment() {
    #expect(resolveDataDir(arguments: ["Waymark", "--data-dir", "/tmp/x"], environment: ["WAYMARK_DATA_DIR": "/tmp/y"])
            == (URL(filePath: "/tmp/x"), false))
    #expect(resolveDataDir(arguments: ["Waymark"], environment: ["WAYMARK_DATA_DIR": "/tmp/y"]) == (URL(filePath: "/tmp/y"), false))
    #expect(resolveDataDir(arguments: ["Waymark"], environment: [:]) == (URL(filePath: defaultDataDir()), true))
}

/// Trying the app on another folder leaves the person's Spotlight alone.
@Test func onlyTheSharedNotesFolderReachesTheSystemsSpotlight() {
    #expect(CoreSpotlightIndex(arguments: ["Waymark", "--data-dir", "/tmp/x"], environment: [:]) == nil)
    #expect(CoreSpotlightIndex(arguments: ["Waymark"], environment: ["WAYMARK_DATA_DIR": "/tmp/y"]) == nil)
    #expect(CoreSpotlightIndex(arguments: ["Waymark"], environment: [:]) != nil)
}

@Test func singleEditIsUTF16AndKeepsSurrogates() {
    #expect(singleEdit(from: "👋x", to: "👋y") == TextEdit(from: 2, to: 3, insert: "y"))
    #expect(singleEdit(from: "a👋", to: "a👍") == TextEdit(from: 1, to: 3, insert: "👍"))
    #expect(singleEdit(from: "abc", to: "abXc") == TextEdit(from: 2, to: 2, insert: "X"))
    #expect(singleEdit(from: "same", to: "same") == nil)
}

/// `|` is the cursor; two of them, a selection.
private func moved(_ from: String, _ to: String) -> String {
    let parts = from.components(separatedBy: "|").map { $0.utf16.count }
    let selection = NSRange(location: parts[0], length: parts.count > 2 ? parts[1] : 0)
    let s = movedSelection(selection, from: from.replacingOccurrences(of: "|", with: ""), to: to)
    let text = NSMutableString(string: to)
    if s.length > 0 { text.insert("|", at: NSMaxRange(s)) }
    text.insert("|", at: s.location)
    return text as String
}

/// Where a text view alone takes a cursor between two changes: to the end of the last.
@Test func movedSelectionStaysByItsWords() {
    let one = "[[Key]] and [[Key]], [[Key]] too"
    #expect(moved("|[[Old]] and [[Old]], [[Old]] too", one) == "|[[Key]] and [[Key]], [[Key]] too")
    #expect(moved("[[Old]]| and [[Old]], [[Old]] too", one) == "[[Key]]| and [[Key]], [[Key]] too")
    #expect(moved("[[Old]] an|d [[Old]], [[Old]] too", one) == "[[Key]] an|d [[Key]], [[Key]] too")
    #expect(moved("[[Old]] and |[[Old]], [[Old]] too", one) == "[[Key]] and |[[Key]], [[Key]] too")
    #expect(moved("[[Old]] and [[Old]],| [[Old]] too", one) == "[[Key]] and [[Key]],| [[Key]] too")
    #expect(moved("[[Old]] and [[Old]], [[Old]]| too", one) == "[[Key]] and [[Key]], [[Key]]| too")
    #expect(moved("[[Old]] and [[Old]], [[Old]] too|", one) == "[[Key]] and [[Key]], [[Key]] too|")
    // Inside a link that changes: behind the new title, before the brackets.
    #expect(moved("[[Old]] and [[O|ld]], [[Old]] too", one) == "[[Key]] and [[Key|]], [[Key]] too")
    #expect(moved("[[Old]] and [[Old|]], [[Old]] too", one) == "[[Key]] and [[Key|]], [[Key]] too")
    #expect(moved("[[Old]] and [[|Old]], [[Old]] too", one) == "[[Key]] and [[|Key]], [[Key]] too")
    #expect(moved("[[Old]] |and| [[Old]]", "[[Key ring]] and [[Key ring]]") == "[[Key ring]] |and| [[Key ring]]")
    #expect(moved("[[|Old]] and [[Old|]]", "[[K]] and [[K]]") == "[[|K]] and [[K|]]")
    #expect(moved("same| text", "same text") == "same| text")
}

@Test func movedSelectionAcrossLinesAndEmoji() {
    let old = "a [[Old]]\nb [[Old]] x\n\nc [[Old]]"
    #expect(moved(old.replacing("x", with: "x|"), old.replacing("Old", with: "A longer one")) == "a [[A longer one]]\nb [[A longer one]] x|\n\nc [[A longer one]]")
    #expect(moved(old.replacing("\n\nc", with: "\n|\nc"), old.replacing("Old", with: "K")) == "a [[K]]\nb [[K]] x\n|\nc [[K]]")
    // Lines come and go: an agent's edit.
    #expect(moved("one\ntwo |here\nthree", "zero\none\ntwo here\nmore\nthree!") == "zero\none\ntwo |here\nmore\nthree!")
    #expect(moved("[[😀]] 👩‍👩‍👧| and [[😀]]", "[[😁😀]] 👩‍👩‍👧 and [[😁😀]]") == "[[😁😀]] 👩‍👩‍👧| and [[😁😀]]")
    // Never inside a character.
    #expect(moved("a😀|😁b😀c", "x😁b😁y") == "x|😁b😁y")
    // A long note: only the cursor's own line is looked at.
    let long = String(repeating: "word [[Old]] and more of it\n", count: 3000)
    #expect(moved("[[Old]]\n\(long)here| [[Old]]\n\(long)", "[[Key]]\n\(long.replacing("Old", with: "Key"))here [[Key]]\n\(long.replacing("Old", with: "Key"))")
        .contains("\nhere| [[Key]]\n"))
    // A paragraph too long to compare: around its one link it holds.
    let words = String(repeating: "word ", count: 2000)
    #expect(moved("[[Old]]\n\(words)|[[Old]] \(words)", "[[Key ring]]\n\(words)[[Key ring]] \(words)") == "[[Key ring]]\n\(words)|[[Key ring]] \(words)")
    #expect(moved("[[Old]]\n\(words)[[Old]] an|d \(words)", "[[K]]\n\(words)[[K]] and \(words)") == "[[K]]\n\(words)[[K]] an|d \(words)")
}
