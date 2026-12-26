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

/// Where a selection in `old` belongs once the text is `new`: by the same words, also between
/// two changes, where a text view would move it to the end of the last one.
public func movedSelection(_ s: NSRange, from old: String, to new: String) -> NSRange {
    guard let e = singleEdit(from: old, to: new) else { return s }
    let start = movedCaret(s.location, past: e, from: old, to: new)
    return NSRange(location: start, length: s.length == 0 ? 0 : movedCaret(NSMaxRange(s), past: e, from: old, to: new) - start)
}

private func movedCaret(_ at: Int, past e: TextEdit, from old: String, to new: String) -> Int {
    let first = Int(e.from), last = Int(e.to)
    if at <= first { return at }
    if at >= last { return at - (last - first) + e.insert.utf16.count }
    var a = Array(old.utf16)[first..<last], b = Array(e.insert.utf16)[...]
    var at = at - first, moved = first
    // As many lines as before, as when links change: only the cursor's own is looked at.
    let was = a.split(separator: 10, omittingEmptySubsequences: false)
    let now = b.split(separator: 10, omittingEmptySubsequences: false)
    if was.count == now.count {
        var i = 0
        while at > was[i].count { at -= was[i].count + 1; moved += now[i].count + 1; i += 1 }
        (a, b) = (was[i], now[i])
    }
    // ponytail: a longer line that changed goes to its end; word by word if that ever matters.
    guard a.count <= 4000, b.count <= 4000 else { return moved + b.count }
    var removed: Set<Int> = [], inserted: Set<Int> = []
    for c in Array(b).difference(from: Array(a)) {
        switch c {
        case .remove(let i, _, _): removed.insert(i)
        case .insert(let i, _, _): inserted.insert(i)
        }
    }
    // Right behind the letter it was behind, or behind what took that letter's place.
    var place = 0
    for i in 0..<at where !removed.contains(i) {
        while inserted.contains(place) { place += 1 }
        place += 1
    }
    if at > 0, removed.contains(at - 1) { while inserted.contains(place) { place += 1 } }
    moved += place
    let text = new as NSString
    guard moved < text.length else { return moved }
    let letter = text.rangeOfComposedCharacterSequence(at: moved)   // never inside one
    return letter.location == moved ? moved : NSMaxRange(letter)
}
