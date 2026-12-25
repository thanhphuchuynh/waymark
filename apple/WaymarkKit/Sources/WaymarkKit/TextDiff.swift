import Foundation

/// The one replacement that turns `old` into `new`, in UTF-16 offsets (what the core and
/// NSTextView use). Never splits a surrogate pair. `nil` when they're equal.
public func singleEdit(from old: String, to new: String) -> TextEdit? {
    let a = Array(old.utf16), b = Array(new.utf16)
    if a == b { return nil }
    var p = 0
    while p < a.count, p < b.count, a[p] == b[p] { p += 1 }
    var s = 0
    while s < a.count - p, s < b.count - p, a[a.count - 1 - s] == b[b.count - 1 - s] { s += 1 }
    // Don't cut between a high and a low surrogate.
    if p > 0, UTF16.isLeadSurrogate(a[p - 1]) { p -= 1 }
    if s > 0, UTF16.isTrailSurrogate(a[a.count - s]) { s -= 1 }
    let insert = String(decoding: b[p..<(b.count - s)], as: UTF16.self)
    return TextEdit(from: UInt32(p), to: UInt32(a.count - s), insert: insert)
}
