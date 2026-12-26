import Foundation

public enum TableAction: String, CaseIterable, Sendable {
    case nextCell, previousCell, newRow, insertTable, rowAbove, rowBelow, columnLeft, columnRight
    case alignLeft, alignCenter, alignRight, deleteRow, deleteColumn, lineUp
}

/// nil: not in a table, or the action isn't possible there. An edit of nothing only moves the caret.
public func tableCommand(_ text: String, selection: NSRange, _ action: TableAction) -> TextCommand? {
    if action == .insertTable { return insertTable(text, selection) }
    if action == .lineUp { return lineUp(text, tableAt: selection.location, keeping: selection) }
    guard let t = TableLines(text, at: selection.location) else { return nil }
    let n = t.table.aligns.count
    var lines = t.lines
    // Lines count as in the note: 0 is the header, 1 the delimiter row, the body starts at 2.
    let row = t.row, column = max(0, t.column)
    /// A short row still has every column, and a long one its extra cells.
    func width(_ i: Int) -> Int { max(n, t.cells(i).count) }
    func go(_ i: Int, _ cell: Int) -> TextCommand? {
        if i == lines.count {
            lines.append(emptyRow(n))
        } else if cell >= t.cells(i).count {
            let missing = n - t.cells(i).count
            var line = lines[i]
            while line.unicodeScalars.last?.properties.isWhitespace == true { line.unicodeScalars.removeLast() }
            if !hasTrailingPipe(line) { line += " |" }
            lines[i] = line + String(repeating: "  |", count: missing)
        }
        return t.command(lines, caretIn: i, cell: cell)
    }
    func newRow(at i: Int) -> TextCommand? {
        lines.insert(emptyRow(n), at: i)
        return t.command(lines, caretIn: i, cell: min(column, n - 1))
    }

    switch action {
    case .nextCell:
        // The delimiter row counts as the header's last cell.
        let (i, c) = row == 1 ? (0, n - 1) : (row, column)
        if c + 1 < width(i) { return go(i, c + 1) }
        return go(i == 0 ? 2 : i + 1, 0)
    case .previousCell:
        if row == 1 { return go(0, n - 1) }
        if column > 0 { return go(row, column - 1) }
        if row == 0 { return nil }
        let i = row == 2 ? 0 : row - 1
        return go(i, width(i) - 1)
    case .newRow:
        // At the very start of the table ↩ is a plain line break.
        guard selection.location > t.range.location else { return nil }
        if row >= 2, row == lines.count - 1, t.cells(row).allSatisfy({ $0.length == 0 }) {
            // ↩ in an empty last row leaves the table: the row goes, one blank line stays before the caret.
            let line = t.table.body[row - 2].line, eol = t.eol
            return TextCommand(line, eol, NSRange(location: line.location + eol.utf16.count, length: 0))
        }
        return newRow(at: max(row + 1, 2))
    case .rowAbove:
        return row < 2 ? nil : newRow(at: row)
    case .rowBelow:
        return newRow(at: max(row + 1, 2))
    case .deleteRow:
        guard row >= 2 else { return nil }
        lines.remove(at: row)
        // The row that takes its place, else the one above, else the header.
        let i = row < lines.count ? row : row > 2 ? row - 1 : 0
        return t.command(lines, caretIn: i, cell: column)
    case .columnLeft, .columnRight:
        guard t.column < n else { return nil }
        let new = action == .columnLeft ? column : column + 1, target = row == 1 ? 0 : row
        for i in lines.indices {
            var cells = t.texts(i)
            // A row too short to reach the new column stays as it is, unless the caret goes there.
            guard cells.count >= new || i == target else { continue }
            while cells.count < new { cells.append("") }
            cells.insert(i == 1 ? "---" : "", at: new)
            lines[i] = written(cells)
        }
        return t.command(lines, caretIn: target, cell: new)
    case .deleteColumn:
        guard n > 1, t.column < n else { return nil }
        for i in lines.indices {
            var cells = t.texts(i)
            guard column < cells.count else { continue }
            cells.remove(at: column)
            lines[i] = written(cells)
        }
        return t.command(lines, caretIn: row == 1 ? 0 : row, cell: min(column, n - 2))
    case .alignLeft, .alignCenter, .alignRight:
        guard t.column < n else { return nil }
        let align: Table.Align = action == .alignLeft ? .left : action == .alignCenter ? .center : .right
        let cell = t.cells(1)[column], line = lines[1] as NSString
        if t.table.aligns[column] != align {
            lines[1] = line.replacingCharacters(in: cell, with: delimiterCell(align, width: max(3, cell.length)))
        }
        // Only the delimiter row changes, so the caret keeps its place.
        let edit = t.edit(lines)
        let delta = (lines[1] as NSString).length - line.length
        var at = selection.location
        let from = t.table.delimiter.location + cell.location, to = from + cell.length
        if at >= to { at += delta } else if at > from { at = min(at, to + delta) }
        return TextCommand(edit?.range ?? NSRange(location: selection.location, length: 0), edit?.insert ?? "",
                           NSRange(location: at, length: 0))
    case .insertTable, .lineUp:
        return nil   // done above
    }
}

/// What `tableCommand` can do when `selection` and `click` are in one row of a table; nil when they aren't. For a menu:
/// each command by itself reads the whole note.
public func tableActions(_ text: String, selection: NSRange, click: Int) -> Set<TableAction>? {
    guard let t = TableLines(text, at: selection.location) else { return nil }
    let start = t.starts[t.row], end = start + (t.lines[t.row] as NSString).length
    // A row selected with its line break is still one row.
    guard NSMaxRange(selection) <= end + t.eol.utf16.count, start <= click, click <= end else { return nil }
    let columns = t.table.aligns.count
    var can: Set = [TableAction.rowBelow]
    if t.row >= 2 { can.formUnion([.rowAbove, .deleteRow]) }
    // With several cells selected they would act on the first, not on the clicked one. A right-click selects a pipe: that is one.
    let last = cellIndex(t.lines[t.row] as NSString, NSMaxRange(selection) - start, columns: columns)
    if t.column < columns, selection.length < 2 || max(0, t.column) == max(0, last) {
        can.formUnion([.columnLeft, .columnRight, .alignLeft, .alignCenter, .alignRight])
        if columns > 1 { can.insert(.deleteColumn) }
    }
    if lineUp(text, tableAt: selection.location, keeping: selection) != nil { can.insert(.lineUp) }
    return can
}

/// Lines up the table that contains `offset` and moves `selection` along. nil when nothing would change, or over 200 rows.
public func lineUp(_ text: String, tableAt offset: Int, keeping selection: NSRange) -> TextCommand? {
    guard let t = TableLines(text, at: offset), t.table.body.count <= 200 else { return nil }
    let aligns = t.table.aligns, rows = t.lines.indices.map(t.texts)
    let widths = aligns.indices.map { c in
        rows.indices.reduce(3) { w, i in i != 1 && c < rows[i].count ? max(w, displayWidth(rows[i][c])) : w }
    }
    let lines = rows.indices.map { i in
        if i == 1 { return written(aligns.indices.map { delimiterCell(aligns[$0], width: widths[$0]) }) }
        var cells = rows[i]
        while cells.count < aligns.count { cells.append("") }
        for c in aligns.indices {   // extra cells stay as typed
            let pad = widths[c] - displayWidth(cells[c])
            let left = aligns[c] == .right ? pad : aligns[c] == .center ? pad / 2 : 0
            cells[c] = String(repeating: " ", count: left) + cells[c] + String(repeating: " ", count: pad - left)
        }
        return written(cells)
    }
    guard let edit = t.edit(lines) else { return nil }
    let new = (text as NSString).replacingCharacters(in: edit.range, with: edit.insert) as NSString
    guard hasTable(new as String, at: t.range.location) else { return nil }
    let delta = new.length - (text as NSString).length
    let starts = lineStarts(new, from: t.range.location, count: lines.count)
    /// Where a position of the old text is now: in the same cell, as far into its text.
    func moved(_ p: Int) -> Int {
        if p < edit.range.location { return p }
        if p > NSMaxRange(edit.range) { return p + delta }
        let i = t.starts.lastIndex { $0 <= p } ?? 0
        let x = p - t.starts[i], old = t.lines[i] as NSString, line = lines[i] as NSString
        if t.lines[i] == lines[i] { return starts[i] + min(x, line.length) }
        let pipes = pipes(old), cells = t.cells(i), filled = tableCells(line, NSRange(location: 0, length: line.length))
        let c = max(0, cellIndex(old, x, columns: aligns.count))
        // In a missing column: the cell that lining up has just written.
        if c >= cells.count { return starts[i] + filled[c].location }
        if hasLeadingPipe(old), x <= pipes[0] { return starts[i] }
        if hasTrailingPipe(t.lines[i]), x > pipes[pipes.count - 1] {
            // The end of the line, but in a short row that would be another column.
            return starts[i] + (cells.count < aligns.count ? NSMaxRange(filled[c]) : line.length)
        }
        return starts[i] + filled[c].location + max(0, min(x - cells[c].location, filled[c].length))
    }
    let from = moved(selection.location)
    return TextCommand(edit.range, edit.insert, NSRange(location: from, length: moved(NSMaxRange(selection)) - from))
}

/// 3×2: three columns, a header and two empty rows, below the caret's line or on it when it is blank.
private func insertTable(_ text: String, _ selection: NSRange) -> TextCommand? {
    let inTable = noteBlocks(text).contains {
        if case .table = $0.kind { $0.range.location <= selection.location && selection.location <= NSMaxRange($0.range) }
        else { false }
    }
    guard !inTable else { return nil }
    let s = text as NSString, eol = text.utf16.contains(13) ? "\r\n" : "\n"
    var start = 0, end = 0, contentsEnd = 0
    s.getLineStart(&start, end: &end, contentsEnd: &contentsEnd, for: NSRange(location: NSMaxRange(selection), length: 0))
    func isBlank(at pos: Int) -> Bool {
        isBlankText(s.substring(with: s.lineRange(for: NSRange(location: pos, length: 0))))
    }
    let blank = isBlankText(s.substring(with: NSRange(location: start, length: contentsEnd - start)))
    let at = blank ? NSRange(location: start, length: contentsEnd - start) : NSRange(location: contentsEnd, length: 0)
    let before = !blank ? eol + eol : start > 0 && !isBlank(at: start - 1) ? eol : ""
    let after = end > contentsEnd && end < s.length && !isBlank(at: end) ? eol : ""
    let table = [emptyRow(3), written(["---", "---", "---"]), emptyRow(3), emptyRow(3)].joined(separator: eol)
    let insert = before + table + after
    let top = at.location + before.utf16.count
    // Inside a code block, say, it wouldn't be a table.
    guard hasTable(s.replacingCharacters(in: at, with: insert), at: top) else { return nil }
    return TextCommand(at, insert, NSRange(location: top + 2, length: 0))
}

/// The table around an offset, line by line, and where in it the offset is.
private struct TableLines {
    let text: NSString, range: NSRange, table: Table, eol: String
    let lines: [String], starts: [Int]
    let row: Int      // the line of `offset`
    let column: Int   // cells before `offset` in that line; past the last column in an extra cell (see cellIndex)

    init?(_ text: String, at offset: Int) {
        let s = text as NSString
        for block in noteBlocks(text) where block.range.location <= offset && offset <= NSMaxRange(block.range) {
            guard case .table(let t) = block.kind, !holdsSeparator(s, block.range) else { continue }
            let ranges = [t.header.line, t.delimiter] + t.body.map(\.line)
            self.text = s; range = block.range; table = t
            eol = s.substring(with: NSRange(location: NSMaxRange(t.header.line),
                                            length: t.delimiter.location - NSMaxRange(t.header.line)))
            lines = ranges.map(s.substring(with:))
            starts = ranges.map(\.location)
            row = ranges.lastIndex { $0.location <= offset }!
            column = cellIndex(lines[row] as NSString, offset - ranges[row].location, columns: t.aligns.count)
            return
        }
        return nil
    }

    func cells(_ i: Int) -> [NSRange] {
        let line = lines[i] as NSString
        return tableCells(line, NSRange(location: 0, length: line.length))
    }

    func texts(_ i: Int) -> [String] { cells(i).map((lines[i] as NSString).substring(with:)) }

    /// One edit over the smallest run of whole lines that differ. nil when none do.
    func edit(_ new: [String]) -> (range: NSRange, insert: String)? {
        var p = 0, q = 0
        while p < min(lines.count, new.count), lines[p] == new[p] { p += 1 }
        while q < min(lines.count, new.count) - p, lines[lines.count - 1 - q] == new[new.count - 1 - q] { q += 1 }
        let old = p..<lines.count - q, insert = new[p..<new.count - q].joined(separator: eol)
        func end(_ i: Int) -> Int { starts[i] + (lines[i] as NSString).length }
        func span(_ a: Int, _ b: Int) -> NSRange { NSRange(location: a, length: b - a) }
        if old.isEmpty {
            if p == new.count - q { return nil }
            return p < lines.count ? (span(starts[p], starts[p]), insert + eol) : (span(end(p - 1), end(p - 1)), eol + insert)
        }
        if p == new.count - q {   // lines go, each with one line break
            return q > 0 ? (span(starts[p], starts[old.upperBound]), "") : (span(end(p - 1), end(lines.count - 1)), "")
        }
        return (span(starts[p], end(old.upperBound - 1)), insert)
    }

    /// The edit that makes the table `new`, with the caret at the end of a cell's text.
    func command(_ new: [String], caretIn row: Int, cell: Int) -> TextCommand? {
        let e = edit(new)
        let after = (e.map { text.replacingCharacters(in: $0.range, with: $0.insert) } ?? text as String) as NSString
        guard hasTable(after as String, at: range.location) else { return nil }
        let line = new[row] as NSString
        let cells = tableCells(line, NSRange(location: 0, length: line.length))
        // A short row keeps the caret in its missing column if the space for that is there.
        let missing = cell >= cells.count && cells.count < table.aligns.count
            && hasTrailingPipe(new[row]) && new[row].unicodeScalars.last?.properties.isWhitespace == true
        let x = missing || cells.isEmpty ? line.length : NSMaxRange(cells[min(cell, cells.count - 1)])
        let caret = NSRange(location: lineStarts(after, from: range.location, count: row + 1)[row] + x, length: 0)
        return TextCommand(e?.range ?? NSRange(location: caret.location, length: 0), e?.insert ?? "", caret)
    }
}

/// Whether the table at `range` shares its lines with U+2028, U+2029 or U+0085. `noteBlocks` ends a line
/// there and GFM doesn't, so rewriting such a table would break a row in two.
private func holdsSeparator(_ s: NSString, _ range: NSRange) -> Bool {
    let breaks = CharacterSet(charactersIn: "\n\r")
    let before = s.rangeOfCharacter(from: breaks, options: .backwards, range: NSRange(location: 0, length: range.location))
    let from = before.location == NSNotFound ? 0 : NSMaxRange(before)
    let after = s.rangeOfCharacter(from: breaks, range: NSRange(location: NSMaxRange(range), length: s.length - NSMaxRange(range)))
    let to = after.location == NSNotFound ? s.length : after.location
    return s.rangeOfCharacter(from: CharacterSet(charactersIn: "\u{2028}\u{2029}\u{85}"),
                              range: NSRange(location: from, length: to - from)).location != NSNotFound
}

/// Whether a table starts at `location`. An edit must leave it there: a header cell like ":-:", once it has
/// pipes around it, can read as the delimiter row of the line above.
private func hasTable(_ text: String, at location: Int) -> Bool {
    noteBlocks(text).contains {
        if case .table = $0.kind { $0.range.location == location } else { false }
    }
}

private func lineStarts(_ s: NSString, from: Int, count: Int) -> [Int] {
    var out = [from]
    while out.count < count { out.append(NSMaxRange(s.lineRange(for: NSRange(location: out.last!, length: 0)))) }
    return out
}

/// Where the pipes that split a line are: those without a backslash, as in `tableCells`.
private func pipes(_ line: NSString) -> [Int] {
    var out: [Int] = [], escaped = false
    for i in 0..<line.length {
        let c = line.character(at: i)
        if c == 124, !escaped { out.append(i) }
        escaped = c == 92 && !escaped
    }
    return out
}

/// By its Unicode scalars, here and below: a pipe or a space with a combining mark after it is one Character,
/// neither pipe nor blank, and the mark would be lost with it.
private func isBlankText(_ s: String) -> Bool { s.unicodeScalars.allSatisfy(\.properties.isWhitespace) }

private func hasLeadingPipe(_ line: NSString) -> Bool {
    (line as String).unicodeScalars.drop(while: \.properties.isWhitespace).first == "|"
}

private func hasTrailingPipe(_ line: String) -> Bool {
    let s = line as NSString
    guard let last = pipes(s).last else { return false }
    return isBlankText(s.substring(from: last + 1))
}

/// Which cell of a line the position `x` in it is in. -1 before a leading pipe.
private func cellIndex(_ line: NSString, _ x: Int, columns: Int) -> Int {
    let before = pipes(line).filter { $0 < x }.count
    let column = before - (hasLeadingPipe(line) ? 1 : 0)
    // Past a trailing pipe is still the last cell, except a space or more past it in a short row:
    // that is the next, missing column.
    let count = tableCells(line, NSRange(location: 0, length: line.length)).count
    guard hasTrailingPipe(line as String) else { return column }
    let missing = count < columns && x > (pipes(line).last ?? 0) + 1
    return missing ? column : min(column, count - 1)
}

private func written(_ cells: [String]) -> String { "| " + cells.joined(separator: " | ") + " |" }

private func emptyRow(_ columns: Int) -> String { "|" + String(repeating: "  |", count: columns) }

private func delimiterCell(_ align: Table.Align, width: Int) -> String {
    let left = align == .left || align == .center, right = align == .right || align == .center
    return (left ? ":" : "") + String(repeating: "-", count: width - (left ? 1 : 0) - (right ? 1 : 0)) + (right ? ":" : "")
}

// East Asian wide and full-width characters (UAX #11). Emoji are found by their Unicode properties.
private let wideRanges: [ClosedRange<UInt32>] = [
    0x1100...0x115F, 0x2329...0x232A, 0x2E80...0x303E, 0x3041...0x33FF, 0x3400...0x4DBF, 0x4E00...0x9FFF,
    0xA000...0xA4CF, 0xA960...0xA97F, 0xAC00...0xD7A3, 0xF900...0xFAFF, 0xFE10...0xFE19, 0xFE30...0xFE6F,
    0xFF00...0xFF60, 0xFFE0...0xFFE6, 0x16FE0...0x16FE4, 0x17000...0x18CFF, 0x1AFF0...0x1B2FF,
    0x1F200...0x1F2FF, 0x20000...0x2FFFD, 0x30000...0x3FFFD,
]

/// The columns a text takes in a fixed-width font: 2 for a wide character or an emoji, otherwise 1.
func displayWidth(_ s: String) -> Int {
    s.reduce(0) { total, character in
        let scalars = character.unicodeScalars
        let first = scalars.first!
        let wide = first.properties.isEmojiPresentation
            || first.properties.isEmoji && scalars.contains("\u{FE0F}")
            || wideRanges.contains { $0.contains(first.value) }
        return total + (wide ? 2 : 1)
    }
}
