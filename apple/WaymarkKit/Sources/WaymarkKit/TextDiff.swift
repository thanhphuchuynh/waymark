import Foundation

/// The one replacement that turns `old` into `new`, in UTF-16 offsets (what the core and
/// NSTextView use). Never splits a surrogate pair. `nil` when they're equal.
public func singleEdit(from old: String, to new: String) -> TextEdit? {
    let a = Array(old.utf16), b = Array(new.utf16)
    guard let (p, s) = commonEnds(a[...], b[...]) else { return nil }
    return replacement(a[...], b[...], p, s)
}

/// `old` to `new` as the edits a save sends, in order, with offsets in `old`; empty when equal.
/// A change across lines is split, so that it merges with a change made somewhere else at the
/// same time: one replacement over two devices' line-up of a table would leave it there twice.
/// No edit cuts a character made of several (an accent, a flag): half of one would merge broken.
public func smallEdits(from old: String, to new: String) -> [TextEdit] {
    let a = Array(old.utf16), b = Array(new.utf16)
    guard var (p, s) = commonEnds(a[...], b[...]) else { return [] }
    if a[p..<a.count - s].contains(10) || b[p..<b.count - s].contains(10), let edits = lineEdits(a, b, p, s) {
        return edits
    }
    let o = old as NSString, n = new as NSString
    func start(_ t: NSString, _ i: Int) -> Int { i < t.length ? t.rangeOfComposedCharacterSequence(at: i).location : i }
    func end(_ t: NSString, _ i: Int) -> Int {
        guard i > 0, i < t.length else { return i }
        let r = t.rangeOfComposedCharacterSequence(at: i)
        return r.location < i ? NSMaxRange(r) : i
    }
    // Back and forward until both texts have a boundary there.
    while case let q = min(start(o, p), start(n, p)), q < p { p = q }
    while case let t = min(o.length - end(o, o.length - s), n.length - end(n, n.length - s)), t < s { s = t }
    return [replacement(a[...], b[...], p, s)]
}

/// How many units `a` and `b` share at the start and at the end. `nil` when they're equal.
private func commonEnds(_ a: ArraySlice<UInt16>, _ b: ArraySlice<UInt16>) -> (Int, Int)? {
    if a == b { return nil }
    var p = 0
    while p < a.count, p < b.count, a[a.startIndex + p] == b[b.startIndex + p] { p += 1 }
    var s = 0
    while s < a.count - p, s < b.count - p, a[a.endIndex - 1 - s] == b[b.endIndex - 1 - s] { s += 1 }
    // Don't cut between a high and a low surrogate.
    if p > 0, UTF16.isLeadSurrogate(a[a.startIndex + p - 1]) { p -= 1 }
    if s > 0, UTF16.isTrailSurrogate(a[a.endIndex - s]) { s -= 1 }
    return (p, s)
}

/// The edit that leaves `p` units at the start and `s` at the end. `at`: where `a` is in the old text.
private func replacement(_ a: ArraySlice<UInt16>, _ b: ArraySlice<UInt16>, _ p: Int, _ s: Int, at: Int = 0) -> TextEdit {
    TextEdit(from: UInt32(at + p), to: UInt32(at + a.count - s),
             insert: String(decoding: b[(b.startIndex + p)..<(b.endIndex - s)], as: UTF16.self))
}

/// The changed lines, compared one with one. `nil` when their number changed, or there is too much to compare.
// ponytail: a real line diff if merges of long pastes turn out badly. Lines that have nothing in common
// are the slow case (400 of 400 characters: seconds); budget the work or diff off the main actor then.
private func lineEdits(_ a: [UInt16], _ b: [UInt16], _ p: Int, _ s: Int) -> [TextEdit]? {
    let first = a[..<p].lastIndex(of: 10).map { $0 + 1 } ?? 0
    let last = a[(a.count - s)...].firstIndex(of: 10) ?? a.count
    let old = a[first..<last].split(separator: 10, omittingEmptySubsequences: false)
    let new = b[first..<(b.count - (a.count - last))].split(separator: 10, omittingEmptySubsequences: false)
    guard old.count == new.count, old.count > 1 else { return nil }
    let changed = zip(old, new).filter { $0 != $1 }
    guard changed.count <= 400, changed.allSatisfy({ $0.count <= 2000 && $1.count <= 2000 }) else { return nil }
    return changed.flatMap { characterEdits($0, $1) }
}

/// One line's edits. The characters that aren't padding are matched first, so that moving a cell's
/// padding to its other side never takes the text out and puts it in again; then what is between them.
private func characterEdits(_ old: ArraySlice<UInt16>, _ new: ArraySlice<UInt16>) -> [TextEdit] {
    // Code units, not Characters: two spellings of "é" are equal as Characters.
    func characters(_ line: ArraySlice<UInt16>) -> [[UInt16]] {
        String(decoding: line, as: UTF16.self).map { Array($0.utf16) }
    }
    let a = characters(old), b = characters(new)
    func isText(_ c: [UInt16]) -> Bool { c != [32] && c != [9] }
    let ia = a.indices.filter { isText(a[$0]) }, ib = b.indices.filter { isText(b[$0]) }
    var removed = Set<Int>(), inserted = Set<Int>()
    for change in ib.map({ b[$0] }).difference(from: ia.map({ a[$0] })) {
        switch change {
        case .remove(let i, _, _): removed.insert(ia[i])
        case .insert(let i, _, _): inserted.insert(ib[i])
        }
    }
    let kept = zip(ia.filter { !removed.contains($0) }, ib.filter { !inserted.contains($0) })

    var edits: [TextEdit] = []
    var i = 0, j = 0, at = old.startIndex   // `at`: the offset of a[i] in the old text
    for (x, y) in Array(kept) + [(a.count, b.count)] {
        let gap = Array(a[i..<x].joined()), into = Array(b[j..<y].joined())
        // Between two kept characters, leave what both sides start and end with.
        var head = 0, tail = 0
        while head < min(x - i, y - j), a[i + head] == b[j + head] { head += 1 }
        while tail < min(x - i, y - j) - head, a[x - 1 - tail] == b[y - 1 - tail] { tail += 1 }
        if i + head < x - tail || j + head < y - tail {
            edits.append(replacement(gap[...], into[...], a[i..<i + head].joined().count,
                                     a[(x - tail)..<x].joined().count, at: at))
        }
        at += gap.count + (x < a.count ? a[x].count : 0)
        (i, j) = (x + 1, y + 1)
    }
    return edits
}
