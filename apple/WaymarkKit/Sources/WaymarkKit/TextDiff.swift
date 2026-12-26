import Foundation

/// The one replacement that turns `old` into `new`, in UTF-16 offsets (what the core and
/// NSTextView use). Never splits a surrogate pair. `nil` when they're equal.
public func singleEdit(from old: String, to new: String) -> TextEdit? {
    let a = units(old as NSString), b = units(new as NSString)
    guard let (p, s) = commonEnds(a[...], b[...]) else { return nil }
    return replacement(a[...], b[...], p, s)
}

/// The characters in one piece. The text of a text view is in many: slow to read one by one, and to compare.
func units(_ s: NSString) -> [unichar] {
    [unichar](unsafeUninitializedCapacity: s.length) { buffer, count in
        count = s.length
        if let start = buffer.baseAddress { s.getCharacters(start, range: NSRange(location: 0, length: count)) }
    }
}

/// The same text in one piece.
func flat(_ s: NSString) -> NSString {
    let units = units(s)
    return NSString(characters: units, length: units.count)
}

/// `old` to `new` as the edits a save sends, in order, with offsets in `old`; empty when equal.
/// A change across lines is split, so that it merges with a change made somewhere else at the
/// same time: one replacement over two devices' line-up of a table would leave it there twice.
/// No edit cuts a character made of several (an accent, a flag): half of one would merge broken.
public func smallEdits(from old: String, to new: String) -> [TextEdit] {
    let a = units(old as NSString), b = units(new as NSString)
    guard var (p, s) = commonEnds(a[...], b[...]) else { return [] }
    if let edits = lineEdits(a, b, p, s) { return edits }
    if let edit = wholeLines(a, b, p) { return [edit] }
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

/// Table rows that only went or only came, from the line break before them to the next one. `p` units in,
/// where the texts first differ, is often inside the next line, when that starts the same: what another device
/// writes in a deleted row would then be in the figures of the next. `nil` for any other change.
private func wholeLines(_ a: [UInt16], _ b: [UInt16], _ p: Int) -> TextEdit? {
    let (long, short) = a.count > b.count ? (a, b) : (b, a), more = long.count - short.count
    guard more > 0, var at = long[...p].lastIndex(of: 10) else { return nil }
    if at > 0, long[at - 1] == 13 { at -= 1 }
    // Only below a table's row, where a pipe keeps the two apart: elsewhere what another device writes at the end of a
    // deleted line would join the line above, and its 500 read 5000.
    guard at > 0, long[at - 1] == 124 else { return nil }   // |
    let rest = short[at...]
    guard rest.isEmpty || rest.first == 10 || rest.first == 13, long[(at + more)...] == rest else { return nil }
    return replacement(a[...], b[...], at, rest.count)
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
/// single line unless it is a table's: a delimiter row, or a row whose padding changed. Two devices'
/// one replacement of it leaves no table, or its cells twice.
// ponytail: the work is counted, not timed, so a busy Mac decides as a quiet one does. 450,000 units is
// under 100 ms in the debug build: 5 for each character of a changed line, and the square of what `diff`
// has to search. A line that doesn't fit, or was rewritten, is one edit; a real line diff, off the main
// actor, would lift that.
// Known limits, where two devices can still break a table: one with no outer pipes or with `|-|-|`, an alignment set
// on one, the first body row deleted on one while the other types in it, and a column deleted on one while the other
// changes the table. That last one can also put a figure in the next column: 100 made 1000 there turns 105 into 1005.
private func lineEdits(_ a: [UInt16], _ b: [UInt16], _ p: Int, _ s: Int) -> [TextEdit]? {
    let first = a[..<p].lastIndex(of: 10).map { $0 + 1 } ?? 0
    let last = a[(a.count - s)...].firstIndex(of: 10) ?? a.count
    let old = a[first..<last].split(separator: 10, omittingEmptySubsequences: false)
    let new = b[first..<(b.count - (a.count - last))].split(separator: 10, omittingEmptySubsequences: false)
    if old.count == 1, new.count == 1, !(isDelimiterRow(old[0]) && isDelimiterRow(new[0])) {
        func unpadded(_ line: ArraySlice<UInt16>) -> [UInt16] { line.filter { $0 != 32 && $0 != 9 } }
        guard old[0].contains(124), unpadded(old[0]) == unpadded(new[0]) else { return nil }
    }
    guard old.count == new.count else { return nil }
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

private func isDelimiterRow(_ line: ArraySlice<UInt16>) -> Bool {
    line.contains(45) && line.allSatisfy { [9, 13, 32, 45, 58, 124].contains($0) }   // - : |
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
    let x = ia.map { a[$0] }, y = ib.map { b[$0] }
    var cells: [(Int, Int)]?
    if isDelimiterRow(old), isDelimiterRow(new) { cells = delimiterMatches(x, y) }
    guard let pairs = cells ?? matches(x, y, &work) else { return nil }
    let kept = pairs.map { (ia[$0.0], ib[$0.1]) }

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

/// `matches` for two delimiter rows with the same pipes, cell by cell: pipe with pipe, colon with colon,
/// the first dash with the first and the last with the last. So new dashes go in between two old ones and
/// the space on each side is an edit of its own: two devices' " ----" side by side would leave a space
/// inside a cell, and no table. `nil` when the number of pipes differs.
private func delimiterMatches(_ a: [[UInt16]], _ b: [[UInt16]]) -> [(Int, Int)]? {
    let pa = a.indices.filter { a[$0] == [124] }, pb = b.indices.filter { b[$0] == [124] }
    guard pa.count == pb.count else { return nil }
    var out: [(Int, Int)] = []
    var i = 0, j = 0
    for (m, n) in zip(pa + [a.count], pb + [b.count]) {
        var (lo, hi, from, to) = (i, m, j, n)
        if lo < hi, from < to, a[lo] == [58], b[from] == [58] {   // :
            out.append((lo, from))
            (lo, from) = (lo + 1, from + 1)
        }
        let colon = lo < hi && from < to && a[hi - 1] == [58] && b[to - 1] == [58]
        if colon { (hi, to) = (hi - 1, to - 1) }
        let dashes = a[lo..<hi].indices.filter { a[$0] == [45] }, into = b[from..<to].indices.filter { b[$0] == [45] }
        let both = min(dashes.count, into.count)
        if both > 0 { out += zip(dashes.prefix(both - 1), into).map { ($0, $1) } + [(dashes.last!, into.last!)] }
        if colon { out.append((hi, to)) }
        if m < a.count, n < b.count { out.append((m, n)) }
        (i, j) = (m + 1, n + 1)
    }
    return out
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

/// Where a selection in `old` belongs once the text is `new`: by the same words, also between
/// two changes, where a text view would move it to the end of the last one.
public func movedSelection(_ s: NSRange, from old: String, to new: String) -> NSRange {
    guard let e = singleEdit(from: old, to: new) else { return s }
    let start = movedCaret(s.location, past: e, from: old, to: new)
    return NSRange(location: start, length: s.length == 0 ? 0 : movedCaret(NSMaxRange(s), past: e, from: old, to: new) - start)
}

/// `e`: any one replacement that turns `old` into `new`.
func movedCaret(_ at: Int, past e: TextEdit, from old: String, to new: String) -> Int {
    let first = Int(e.from), last = Int(e.to)
    if at <= first { return at }
    if at >= last { return at - (last - first) + e.insert.utf16.count }
    var a = units(old as NSString)[first..<last], b = units(e.insert as NSString)[...]
    var at = at - first, moved = first
    // As many lines as before, as when links change: only the cursor's own is looked at.
    let was = a.split(separator: 10, omittingEmptySubsequences: false)
    let now = b.split(separator: 10, omittingEmptySubsequences: false)
    if was.count == now.count {
        var i = 0
        while at > was[i].count { at -= was[i].count + 1; moved += now[i].count + 1; i += 1 }
        (a, b) = (was[i], now[i])
    }
    let (p, s) = commonEnds(a, b) ?? (a.count, 0)
    var place = at
    if at > p, at >= a.count - s {
        place = b.count - (a.count - at)
    } else if at > p {
        // ponytail: between two changes of a longer line it goes to the end; word by word if that ever matters.
        guard a.count <= 4000, b.count <= 4000 else { return moved + b.count }
        var removed: Set<Int> = [], inserted: Set<Int> = []
        for c in Array(b).difference(from: Array(a)) {
            switch c {
            case .remove(let i, _, _): removed.insert(i)
            case .insert(let i, _, _): inserted.insert(i)
            }
        }
        // Right behind the letter it was behind, or behind what took that letter's place.
        place = 0
        for i in 0..<at where !removed.contains(i) {
            while inserted.contains(place) { place += 1 }
            place += 1
        }
        if removed.contains(at - 1) { while inserted.contains(place) { place += 1 } }
    }
    moved += place
    let text = new as NSString
    guard moved < text.length else { return moved }
    let letter = text.rangeOfComposedCharacterSequence(at: moved)   // never inside one
    return letter.location == moved ? moved : NSMaxRange(letter)
}
