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
    if let edits = lineEdits(a, b, p, s) { return edits }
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

/// The changed lines, compared one with one. `nil` when their number changed or over 400 did, and for a
/// single line unless it is a table's delimiter row: two devices' one replacement of it leaves no table.
// ponytail: the work is counted, not timed, so a busy Mac decides as a quiet one does. 450,000 units is
// under 100 ms in the debug build: 5 for each character of a changed line, and the square of what `diff`
// has to search. A line that doesn't fit, or was rewritten, is one edit; a real line diff, off the main
// actor, would lift that.
// Known limit: two devices lining up a table with no outer pipes, or with `|-|-|`, can still break it.
private func lineEdits(_ a: [UInt16], _ b: [UInt16], _ p: Int, _ s: Int) -> [TextEdit]? {
    let first = a[..<p].lastIndex(of: 10).map { $0 + 1 } ?? 0
    let last = a[(a.count - s)...].firstIndex(of: 10) ?? a.count
    let old = a[first..<last].split(separator: 10, omittingEmptySubsequences: false)
    let new = b[first..<(b.count - (a.count - last))].split(separator: 10, omittingEmptySubsequences: false)
    func isDelimiterRow(_ line: ArraySlice<UInt16>) -> Bool {
        line.contains(45) && line.allSatisfy { [9, 13, 32, 45, 58, 124].contains($0) }   // - : |
    }
    guard old.count == new.count, old.count > 1 || isDelimiterRow(old[0]) && isDelimiterRow(new[0]) else { return nil }
    let changed = zip(old, new).filter { $0 != $1 }
    guard changed.count <= 400 else { return nil }
    var work = 0, edits: [TextEdit] = []
    for (x, y) in changed {
        let cost = 5 * (x.count + y.count)
        if work + cost <= 450_000 {
            work += cost
            if let line = characterEdits(x, y, &work) {
                edits += line
                continue
            }
        }
        if var (p, s) = commonEnds(x, y) {
            // Whole words: an "s" that both happen to end with would be missing from one of two rewrites.
            func isBreak(_ c: UInt16) -> Bool { [9, 13, 32, 124].contains(c) }   // 124: |
            while p > 0, !isBreak(x[x.startIndex + p - 1]) { p -= 1 }
            while s > 0, !isBreak(x[x.endIndex - s]) { s -= 1 }
            edits.append(replacement(x, y, p, s, at: x.startIndex))
        }
    }
    return edits
}

/// One line's edits. The characters that aren't padding are matched first, so that moving a cell's
/// padding to its other side never takes the text out and puts it in again; then what is between them.
private func characterEdits(_ old: ArraySlice<UInt16>, _ new: ArraySlice<UInt16>, _ work: inout Int) -> [TextEdit]? {
    // Code units, not Characters: two spellings of "é" are equal as Characters.
    func characters(_ line: ArraySlice<UInt16>) -> [[UInt16]] {
        String(decoding: line, as: UTF16.self).map { Array($0.utf16) }
    }
    let a = characters(old), b = characters(new)
    func isText(_ c: [UInt16]) -> Bool { c != [32] && c != [9] }
    let ia = a.indices.filter { isText(a[$0]) }, ib = b.indices.filter { isText(b[$0]) }
    guard let pairs = matches(ia.map { a[$0] }, ib.map { b[$0] }, &work) else { return nil }
    var kept = pairs.map { (ia[$0.0], ib[$0.1]) }
    // New dashes go in inside a run: the first old one stays a first one and the last a last one, so that
    // the space on each side is an edit of its own. Two devices' " ----" side by side would leave a space
    // inside a delimiter cell, and no table.
    for k in kept.indices {
        let x = kept[k].0
        var y = kept[k].1
        guard a[x] == [45] else { continue }
        if x == 0 || a[x - 1] != [45] {
            let limit = k > 0 ? kept[k - 1].1 : -1
            while y - 1 > limit, b[y - 1] == [45] { y -= 1 }
        }
        if x + 1 == a.count || a[x + 1] != [45] {
            let limit = k + 1 < kept.count ? kept[k + 1].1 : b.count
            while y + 1 < limit, b[y + 1] == [45] { y += 1 }
        }
        kept[k].1 = y
    }

    var edits: [TextEdit] = []
    var i = 0, j = 0, at = old.startIndex   // `at`: the offset of a[i] in the old text
    for (x, y) in kept + [(a.count, b.count)] {
        if i == x, j == y {   // nothing between them, as almost everywhere
            if x < a.count { at += a[x].count }
            (i, j) = (x + 1, y + 1)
            continue
        }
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

/// The positions in `a` and `b` of the characters that stay, in order. `nil` over the limit of work,
/// and for a line that was rewritten.
private func matches(_ a: [[UInt16]], _ b: [[UInt16]], _ work: inout Int) -> [(Int, Int)]? {
    var p = 0, s = 0
    while p < min(a.count, b.count), a[p] == b[p] { p += 1 }
    while s < min(a.count, b.count) - p, a[a.count - 1 - s] == b[b.count - 1 - s] { s += 1 }
    let x = a[p..<a.count - s], y = b[p..<b.count - s]
    var middle: [(Int, Int)] = []
    // Only added or only removed, as when a table is lined up or gets a column: no search needed.
    var short = x.count <= y.count ? x.startIndex : y.startIndex
    let (less, more) = x.count <= y.count ? (x, y) : (y, x)
    for i in more.indices where short < less.endIndex && less[short] == more[i] {
        middle.append(x.count <= y.count ? (short, i) : (i, short))
        short += 1
    }
    if short < less.endIndex {
        work += more.count * more.count   // the longer one: `difference` costs its square even beside a short one
        guard work <= 450_000 else { return nil }
        var removed = Set<Int>(), inserted = Set<Int>()
        for change in y.difference(from: x) {
            switch change {
            case .remove(let i, _, _): removed.insert(p + i)
            case .insert(let i, _, _): inserted.insert(p + i)
            }
        }
        middle = Array(zip(x.indices.filter { !removed.contains($0) }, y.indices.filter { !inserted.contains($0) }))
    }
    // Lines that were rewritten share letters by chance. Merged letter by letter, neither text could be
    // read, so with under three quarters matched the line is one edit. A table's new pipes and dashes don't count.
    // What is only added or only taken out is not a rewrite: as one edit it would type the words beside it again.
    if !x.isEmpty, !y.isEmpty, middle.count * 4 < more.count * 3, more.filter({ ![[124], [45], [58]].contains($0) }).count > middle.count {
        return nil
    }
    return (0..<p).map { ($0, $0) } + middle + (0..<s).map { (a.count - s + $0, b.count - s + $0) }
}
