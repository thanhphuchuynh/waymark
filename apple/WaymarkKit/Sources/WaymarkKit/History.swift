import Foundation
import Observation

/// The core's `HISTORY_PAGE`: a page this long may have older versions after it.
private let historyPage = 200

/// One note's Version History while it is open.
@Observable @MainActor
public final class HistoryModel: Identifiable {
    public let noteId: String
    /// Newest first.
    public private(set) var versions: [NoteVersion] = []
    public private(set) var hasOlder = false
    public private(set) var chosen: NoteVersion?
    /// The chosen version's text, and what changed from it to now.
    public private(set) var text = ""
    public private(set) var lines: [DiffLine] = []
    public private(set) var error: String?
    public var highlight = true
    /// The list, and then the chosen version's text, have arrived.
    public private(set) var isListed = false
    public private(set) var isLoaded = false
    /// How often the core was asked for the list (for tests).
    @ObservationIgnored private(set) var loads = 0

    @ObservationIgnored private let library: Library
    @ObservationIgnored private let flush: @MainActor () async -> Void
    /// Closed, or the note locked: late answers are ignored.
    @ObservationIgnored private var dropped = false
    /// Loads of the list run one after another.
    @ObservationIgnored private var last: Task<Void, Never>?
    /// A `load` not started yet: further asks share it.
    @ObservationIgnored private var waiting: Task<Void, Never>?

    init(noteId: String, library: Library, flush: @escaping @MainActor () async -> Void) {
        self.noteId = noteId
        self.library = library
        self.flush = flush
    }

    public var canRestore: Bool { chosen.map { $0.version != versions.first?.version } ?? false }

    /// Loads the history, or brings it up to date.
    public func load() async {
        let task = waiting ?? after { [weak self] in
            self?.waiting = nil
            await self?.reload()
        }
        waiting = task
        await task.value
    }

    public func showOlder() async {
        await after { [weak self] in await self?.older() }.value
    }

    public func choose(_ v: NoteVersion) async {
        guard !dropped else { return }
        if chosen?.version != v.version { (text, lines, isLoaded) = ("", [], false) }
        chosen = v
        await show()
    }

    /// Late answers are ignored from now on.
    func stop() { dropped = true }

    /// `stop`, and what was loaded goes.
    public func drop() {
        stop()
        (versions, chosen, text, lines, hasOlder, error, isLoaded) = ([], nil, "", [], false, nil, false)
    }

    private func after(_ op: @escaping @MainActor () async -> Void) -> Task<Void, Never> {
        let previous = last
        let task = Task { @MainActor in
            await previous?.value
            await op()
        }
        last = task
        return task
    }

    /// As many versions as were shown (and `more`), down to the chosen one.
    private func reload(more: Int = 0) async {
        guard !dropped else { return }
        await flush()
        let id = noteId, want = versions.count + more, held = chosen
        loads += 1
        do {
            let (list, older) = try await library.run { s in
                var list = try s.history(id: id, before: nil)
                var older = list.count == historyPage
                // A chosen version that grew has a later time: read on until past it.
                func short() -> Bool {
                    if list.count < want { return true }
                    guard let held, let at = held.at, let end = list.last?.at else { return false }
                    return end >= at && !list.contains { $0.version == held.version }
                }
                while older, short() {
                    let next = try s.history(id: id, before: list.last?.version)
                    list += next
                    older = next.count == historyPage
                }
                return (list, older)
            }
            guard !dropped else { return }
            (versions, hasOlder, error, isListed) = (list, older, nil, true)
            chosen = chosen.flatMap { stillChosen($0, in: list) } ?? list.first
            await show()
        } catch {
            if !dropped { (self.error, isListed) = (describe(error), true) }
        }
    }

    private func older() async {
        guard !dropped, hasOlder, let end = versions.last?.version else { return }
        let id = noteId
        do {
            let next = try await library.run { try $0.history(id: id, before: end) }
            guard !dropped else { return }
            versions += next
            hasOlder = next.count == historyPage
        } catch {
            // The cursor was refused: the list again, one page longer.
            await reload(more: historyPage)
        }
    }

    private func show() async {
        guard let v = chosen else { (text, lines) = ("", []); return }
        let id = noteId
        do {
            let (t, l) = try await library.run { (try $0.versionText(id: id, version: v.version), try $0.versionChanges(id: id, version: v.version)) }
            guard !dropped, chosen?.version == v.version else { return }
            (text, lines, error, isLoaded) = (t, l, nil, true)
        } catch {
            if !dropped { self.error = describe(error) }
        }
    }
}

/// The chosen version in a new list: the same one, or, when it grew and has a new token, the
/// oldest one at or after its time.
public func stillChosen(_ old: NoteVersion, in new: [NoteVersion]) -> NoteVersion? {
    if let same = new.first(where: { $0.version == old.version }) { return same }
    guard let at = old.at else { return nil }
    return new.last { $0.at.map { $0 >= at } ?? false }
}

/// `versions` under "Today", "Yesterday" and dates, in the order each day first appears. A time
/// that is missing or outside the calendar is "No date", or "Earlier" for the oldest version.
public func versionDays(_ versions: [NoteVersion], now: Date, calendar: Calendar) -> [(String, [NoteVersion])] {
    let style = Date.FormatStyle(locale: calendar.locale ?? .current, calendar: calendar, timeZone: calendar.timeZone)
        .day().month(.abbreviated).year()
    var days: [(String, [NoteVersion])] = []
    for (i, v) in versions.enumerated() {
        let day: String
        // 1970 to the end of 9999: past that, calendar arithmetic isn't to be trusted.
        if let at = v.at, (0..<253_402_300_800_000).contains(at) {
            let date = Date(timeIntervalSince1970: Double(at) / 1000)
            if calendar.isDate(date, inSameDayAs: now) {
                day = "Today"
            } else if let y = calendar.date(byAdding: .day, value: -1, to: now), calendar.isDate(date, inSameDayAs: y) {
                day = "Yesterday"
            } else {
                day = date.formatted(style)
            }
        } else {
            day = i == versions.count - 1 ? "Earlier" : "No date"
        }
        // One group per day, even when a wrong clock splits it: the heading identifies it.
        if let k = days.firstIndex(where: { $0.0 == day }) { days[k].1.append(v) } else { days.append((day, [v])) }
    }
    return days
}

public func versionWho(_ v: NoteVersion) -> String {
    if let agent = v.agent { return "\(agent) · agent edit" }
    if let source = v.`import` {
        let name = switch source {
        case "applenotes": "Apple Notes"
        case "folder": "Markdown files"
        default: source.prefix(1).uppercased() + source.dropFirst()
        }
        return "Imported from \(name)"
    }
    if let device = v.device, !device.isEmpty { return "You on \(device)" }
    return "You"
}

private func lineCount(_ n: Int) -> String { n == 1 ? "line" : "lines" }

/// `oldest`: the note's first version (not just the oldest one loaded).
public func versionSize(_ v: NoteVersion, oldest: Bool) -> String {
    if oldest { return "created" }
    let (a, r) = (Int(v.added), Int(v.removed))
    return switch (a, r) {
    case (0, 0): "no change"
    case (_, 0): "+\(a) \(lineCount(a))"
    case (0, _): "−\(r) \(lineCount(r))"
    default: "+\(a) −\(r) lines"
    }
}

public func sinceLine(_ lines: [DiffLine]) -> (added: String, removed: String) {
    let added = lines.filter { $0.kind == .added }.count
    let removed = lines.filter { $0.kind == .removed }.count
    return ("+\(added) \(lineCount(added)) added since", "−\(removed) removed")
}
