import Foundation

/// The note list's date: "Just now", "4 min ago", "3 hours ago", "Tuesday", "2 Nov 2026".
public func noteDate(_ ms: Int64, now: Date, calendar: Calendar = .current) -> String {
    let date = Date(timeIntervalSince1970: Double(ms) / 1000)
    let secs = now.timeIntervalSince(date)
    if secs < 60 { return "Just now" }
    if calendar.isDate(date, inSameDayAs: now) {
        if secs < 3600 { return "\(Int(secs / 60)) min ago" }
        let h = Int(secs / 3600)
        return h == 1 ? "1 hour ago" : "\(h) hours ago"
    }
    let days = calendar.dateComponents([.day], from: calendar.startOfDay(for: date), to: calendar.startOfDay(for: now)).day ?? 99
    var style = Date.FormatStyle(locale: calendar.locale ?? .current, calendar: calendar, timeZone: calendar.timeZone)
    if days <= 6 { return date.formatted(style.weekday(.wide)) }
    style = style.day().month(.abbreviated).year()
    return date.formatted(style)
}

public struct SyncLine: Equatable, Sendable {
    public enum Tone: Sendable { case ok, busy, warning, error, off }
    public enum Action: Sendable { case locate, unlock, details, setUp }
    public var title: String
    public var detail: String
    public var tone: Tone
    public var action: Action?
}

/// The device the app runs on, as the shared sync copy names it.
#if os(iOS)
let thisDevice = "iPhone"
#else
let thisDevice = "Mac"
#endif

/// The error's own words: the core's messages are written for people.
public func describe(_ error: Error) -> String {
    switch error as? WaymarkError {
    case .VaultInUse: "Waymark is open in another app."
    // These name an internal id.
    case .NotFound(let m) where m.hasPrefix("note "): "That note is no longer here."
    case .NotFound(let m) where m.hasPrefix("notebook "), .Invalid(let m) where m.hasPrefix("unknown notebook "): "That notebook is no longer here."
    case .NotFound(let m), .Invalid(let m), .Sync(let m), .Io(let m), .PermissionDenied(let m), .NoteLocked(let m): m.prefix(1).uppercased() + m.dropFirst()
    case nil: error.localizedDescription
    }
}

/// Typing in a note that is deleted for good: the editor has the only copy.
let deletedElsewhere = "This note was deleted on another device. Copy your text to keep it."

/// A save failed because the note is deleted for good, also when its file is still here.
func isDeleted(_ error: Error) -> Bool {
    switch error as? WaymarkError {
    case .NotFound(let m): m.hasPrefix("note ")
    case .Invalid(let m): m.hasPrefix("This note was deleted for good")
    default: false
    }
}

/// A server account this device can no longer use until the user signs in again.
public func isSignedOut(_ s: SyncState?) -> Bool {
    guard let s, s.server != nil else { return false }
    return s.locked || s.error?.contains("signed out of the server") == true
}

/// The sidebar's sync status, worded as on the MacStates board.
public func syncLine(_ s: SyncState?, folderExists: Bool, syncing: Bool, now: Date) -> SyncLine {
    guard let s, let target = s.folder ?? s.server else {
        return SyncLine(title: "Not syncing", detail: "Notes stay on this \(thisDevice).", tone: .off, action: .setUp)
    }
    let name = s.folder.map { URL(filePath: $0).lastPathComponent } ?? URL(string: target)?.host() ?? target
    if syncing { return SyncLine(title: "Syncing…", detail: name, tone: .busy, action: nil) }
    if isSignedOut(s) {
        return SyncLine(title: "Signed out — sign in again", detail: "Your notes on this \(thisDevice) are safe.", tone: .warning, action: .details)
    }
    if s.locked { return SyncLine(title: "Sync is locked", detail: "Enter your passphrase to sync.", tone: .warning, action: .unlock) }
    if !folderExists {
        return SyncLine(title: "Sync folder not found",
                        detail: "\(name) was moved or deleted. Your notes on this \(thisDevice) are safe.", tone: .warning, action: .locate)
    }
    if let e = s.error {
        if e.hasSuffix("file(s) in the sync folder could not be read yet"), let n = Int(e.prefix { $0.isNumber }) {
            return SyncLine(title: n == 1 ? "1 change file couldn’t be read" : "\(n) change files couldn’t be read",
                            detail: "Other changes synced.", tone: .error, action: .details)
        }
        // The round worked, but for a damaged note, or a locked one's plain file that can't be removed.
        let unread = e.hasPrefix("Couldn't read the note")
        if unread || e.hasPrefix("Couldn't remove the readable") {
            return SyncLine(title: unread ? "Not everything is synced" : "A readable copy is left",
                            detail: e.replacingOccurrences(of: "on this computer.", with: "on this \(thisDevice)."),
                            tone: .error, action: .details)
        }
        return SyncLine(title: "Sync failed", detail: e, tone: .error, action: .details)
    }
    let when = s.lastSync.map { ms -> String in
        let secs = now.timeIntervalSince(Date(timeIntervalSince1970: Double(ms) / 1000))
        if secs < 60 { return "just now" }
        if secs < 3600 { return "\(Int(secs / 60)) min ago" }
        return noteDate(ms, now: now)
    } ?? "never"
    return SyncLine(title: "Synced \(when)", detail: s.server == nil ? name : "changes arrive instantly", tone: .ok, action: nil)
}
