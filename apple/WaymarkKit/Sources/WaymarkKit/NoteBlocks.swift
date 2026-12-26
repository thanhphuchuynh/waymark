import Foundation

/// Lines of a note that can be shown as one thing: a table, a diagram or a formula.
public struct NoteBlock: Equatable, Sendable {
    public enum Kind: Equatable, Sendable { case table(Table), mermaid(source: String), math(tex: String) }
    public let range: NSRange      // whole lines, without the last line break
    public let kind: Kind
    public init(range: NSRange, kind: Kind) { self.range = range; self.kind = kind }
}

public struct Table: Equatable, Sendable {
    public enum Align: String, Sendable { case none, left, center, right }
    /// `cells` are the trimmed text of the cells as written: a short row has fewer than the header, a long one more.
    public struct Row: Equatable, Sendable {
        public let line: NSRange
        public let cells: [NSRange]
        public init(line: NSRange, cells: [NSRange]) { self.line = line; self.cells = cells }
    }
    public let header: Row, delimiter: NSRange, aligns: [Align], body: [Row]
    public init(header: Row, delimiter: NSRange, aligns: [Align], body: [Row]) {
        self.header = header; self.delimiter = delimiter; self.aligns = aligns; self.body = body
    }
}

private func rx(_ p: String) -> NSRegularExpression { try! NSRegularExpression(pattern: p) }
// The next three are marked's (GFM) rules, so every platform finds the same tables.
private let delimiterLine = rx(#"^ {0,3}(?:\| *)?:?-+:? *(?:\| *:?-+:? *)*(?:\| *)?$"#)
private let listItem = rx(#"^ {0,3}(?:[*+-]|\d{1,9}[.)])(?:[ \t]|$)"#)
/// A line that starts another block: it ends a table, and can't be a table's header.
private let otherBlock = rx(
    #"(?i)^(?: {0,3}(?:(?:-[ \t]*){3,}|(?:_[ \t]*){3,}|(?:\*[ \t]*){3,})$| {0,3}#{1,6}(?:[ \t]|$)| {0,3}>"#
    + #"|(?: {4}| {0,3}\t).| {0,3}(?:`{3,}[^`]*$|~~~)| {0,3}(?:[*+-]|\d{1,9}[.)])(?:[ \t]|$)"#
    + #"| {0,3}</?(?:address|article|aside|base|basefont|blockquote|body|caption|center|col|colgroup|dd|details|dialog|dir|div|dl|dt|fieldset|figcaption|figure|footer|form|frame|frameset|h[1-6]|head|header|hr|html|iframe|legend|li|link|main|menu|menuitem|meta|nav|noframes|ol|optgroup|option|p|param|search|section|summary|table|tbody|td|tfoot|th|thead|title|tr|track|ul)(?:[ \t]+|/?>|$)"#
    + #"| {0,3}<(?:(?:script|pre|style|textarea)(?:[\s>]|$)|!--|\?|![A-Z]|!\[CDATA\[))"#)

/// A line's cells: split at pipes without a backslash, the blank ends beside outer pipes dropped, trimmed.
func tableCells(_ s: NSString, _ l: NSRange) -> [NSRange] {
    var parts: [NSRange] = [], from = l.location, escaped = false
    for i in l.location..<NSMaxRange(l) {
        let c = s.character(at: i)
        if c == 124, !escaped {   // |
            parts.append(NSRange(location: from, length: i - from)); from = i + 1
        }
        escaped = c == 92 && !escaped   // backslash
    }
    parts.append(NSRange(location: from, length: NSMaxRange(l) - from))
    func isSpace(_ i: Int) -> Bool { UnicodeScalar(s.character(at: i))?.properties.isWhitespace == true }
    func isBlank(_ r: NSRange) -> Bool { (r.location..<NSMaxRange(r)).allSatisfy(isSpace) }
    if let p = parts.first, isBlank(p) { parts.removeFirst() }
    if let p = parts.last, isBlank(p) { parts.removeLast() }
    return parts.map { p in
        var a = p.location, b = NSMaxRange(p)
        while a < b, isSpace(a) { a += 1 }
        while b > a, isSpace(b - 1) { b -= 1 }
        // An empty cell: one space after its opening pipe.
        return a < b ? NSRange(location: a, length: b - a) : NSRange(location: p.location + min(1, p.length), length: 0)
    }
}

/// The tables, Mermaid fences and `$$` blocks of a note, in order. One pass over the lines.
// ponytail: HTML blocks and comments aren't tracked, so a table inside one is found here though GFM keeps it HTML.
public func noteBlocks(_ text: String) -> [NoteBlock] { scanBlocks(text).blocks }

/// `fences`: every fenced code block, whole lines, whatever its language and also one that never ends.
func scanBlocks(_ text: String) -> (blocks: [NoteBlock], fences: [NSRange]) {
    let s = flat(text as NSString), text = s as String
    var out: [NoteBlock] = [], fences: [NSRange] = []

    /// The contents of the line that starts at `pos`, and where the next one starts.
    func line(at pos: Int) -> (NSRange, next: Int) {
        var start = 0, end = 0, contentsEnd = 0
        s.getLineStart(&start, end: &end, contentsEnd: &contentsEnd, for: NSRange(location: pos, length: 0))
        return (NSRange(location: start, length: contentsEnd - start), end)
    }
    func matches(_ r: NSRegularExpression, _ l: NSRange) -> Bool { r.firstMatch(in: text, range: l) != nil }
    /// The first character of a line that isn't a space or a tab, and how far in it is.
    func first(_ l: NSRange) -> (char: unichar, indent: Int)? {
        for i in l.location..<NSMaxRange(l) {
            let c = s.character(at: i)
            if c != 32 && c != 9 { return (c, i - l.location) }
        }
        return nil
    }
    func isDelimiter(_ l: NSRange) -> Bool {
        guard let f = first(l), f.indent < 4, "|:-".utf16.contains(f.char), matches(delimiterLine, l) else { return false }
        let t = s.substring(with: l)
        return t.contains("|") || t.contains(":")
    }
    enum Container { case none, quote, list }
    var inside = Container.none, blankSeen = false   // tables in lists and quotes stay source
    var fence: (open: Fence, start: Int, body: [String])?
    var pos = 0
    while pos < s.length {
        let (l, next) = line(at: pos)
        pos = next
        let mark = fenceLine(s, l)
        if let open = fence {
            if let mark, mark.closes(open.open) {
                if open.open.info.lowercased() == "mermaid" {
                    out.append(NoteBlock(range: NSRange(location: open.start, length: NSMaxRange(l) - open.start),
                                         kind: .mermaid(source: open.body.joined(separator: "\n"))))
                }
                fences.append(NSRange(location: open.start, length: next - open.start))
                fence = nil
            } else if open.open.info.lowercased() == "mermaid" {
                var t = s.substring(with: l)[...]
                for _ in 0..<open.open.indent where t.first == " " { t = t.dropFirst() }
                fence?.body.append(String(t))   // in place: a copy per line adds up
            }
            continue
        }
        guard let f = first(l) else {   // blank
            if inside == .quote { inside = .none }
            blankSeen = true
            continue
        }
        if let mark {
            fence = (mark, l.location, [])
            if f.indent < 2 { inside = .none }
            blankSeen = false
            continue
        }

        // `$$x$$` on one line, or a `$$` line with another one further down.
        if f.char == 36, f.indent < 4 {   // $
            let t = s.substring(with: l).trimmingCharacters(in: .whitespaces)
            var tex: String?, end = l
            if t == "$$" {
                var body: [String] = [], p = next
                while p < s.length {
                    let (m, after) = line(at: p)
                    if fenceLine(s, m) != nil { break }   // TeX has no fences
                    let u = s.substring(with: m)
                    if u.trimmingCharacters(in: .whitespaces) == "$$" {
                        tex = body.joined(separator: "\n"); end = m; pos = after
                        break
                    }
                    body.append(u); p = after
                }
            } else if t.count > 4, t.hasPrefix("$$"), t.hasSuffix("$$"), !t.dropFirst(2).dropLast(2).contains("$$") {
                tex = String(t.dropFirst(2).dropLast(2))
            }
            if let tex = tex?.trimmingCharacters(in: .whitespacesAndNewlines) {
                if !tex.isEmpty {
                    out.append(NoteBlock(range: NSRange(location: l.location, length: NSMaxRange(end) - l.location), kind: .math(tex: tex)))
                }
                if f.indent < 2 { inside = .none }   // an indented one stays in its list, as a fence does
                blankSeen = false
                continue
            }
        }

        // Which container is this line in? Only `>`, list markers and lazy lines after them matter.
        if f.char == 62, f.indent < 4 {   // >
            inside = .quote
        } else if "*+-0123456789".utf16.contains(f.char), matches(listItem, l) {
            inside = .list
        } else if inside == .list && blankSeen {
            if f.indent < 2 { inside = .none }
        } else if inside != .none, matches(otherBlock, l) {
            inside = .none
        }
        blankSeen = false

        // A table: this line and a delimiter row under it with as many cells.
        guard inside == .none, pos < s.length else { continue }
        let (d, afterDelimiter) = line(at: pos)
        guard isDelimiter(d), !matches(otherBlock, l) else { continue }
        let header = tableCells(s, l), marks = tableCells(s, d)
        guard !header.isEmpty, header.count == marks.count else { continue }
        let aligns: [Table.Align] = marks.map {
            switch (s.character(at: $0.location) == 58, s.character(at: NSMaxRange($0) - 1) == 58) {   // :
            case (true, true): .center
            case (true, false): .left
            case (false, true): .right
            case (false, false): .none
            }
        }
        var body: [Table.Row] = [], end = d
        pos = afterDelimiter
        while pos < s.length {
            let (r, after) = line(at: pos)
            guard first(r) != nil, !matches(otherBlock, r) else { break }
            body.append(Table.Row(line: r, cells: tableCells(s, r)))
            end = r; pos = after
        }
        let table = Table(header: Table.Row(line: l, cells: header), delimiter: d, aligns: aligns, body: body)
        out.append(NoteBlock(range: NSRange(location: l.location, length: NSMaxRange(end) - l.location), kind: .table(table)))
    }
    if let fence { fences.append(NSRange(location: fence.start, length: s.length - fence.start)) }
    return (out, fences)
}
