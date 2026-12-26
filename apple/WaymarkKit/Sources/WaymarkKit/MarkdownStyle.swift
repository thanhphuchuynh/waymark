import Foundation

/// What a span of note text should look like. Styling never changes the text.
public enum MDStyle: Equatable, Sendable {
    case heading(Int)                   // the heading text, level 1–6
    case mark                           // Markdown syntax: #, **, _, `, ```, >, [[ ]], ](url), bullets
    case bold, italic, strike, code
    case codeBlock(language: String?)   // a whole fenced block, fences included
    case quote
    case link(url: String)              // the text of [text](url)
    case wikiLink(title: String)        // the title inside [[title]]
    case checkbox(checked: Bool)        // the three characters "[ ]" / "[x]"
    case done                           // the text of a checked task
    case image(hash: String)            // a whole ![](wm-img://hash) reference
    case audio(hash: String, name: String)   // a whole ![name](wm-audio://hash) reference
    case math(tex: String)              // the formula between the two $ of $x$
    case placeholder                  // {{date}} and the like, in a template
}

public struct StyleRun: Equatable, Sendable {
    public let range: NSRange
    public let style: MDStyle
    public init(range: NSRange, style: MDStyle) { self.range = range; self.style = style }
}

private enum RX {
    static func r(_ p: String) -> NSRegularExpression { try! NSRegularExpression(pattern: p) }
    static let fence = r(#"^( {0,3})(`{3,}|~{3,})[ \t]*([\w+#.-]*)"#)
    // The `$` sit at the edge of a word, so prices and shell names stay text. The same in every app.
    static let math = r(#"(?<![\\$\p{L}\p{M}\p{N}])\$(?=[^\s$])((?:\\.|[^\\$\n])+?)(?<!\s)\$(?![\p{L}\p{M}\p{N}${(]|_[\p{L}\p{N}_])"#)
    static let placeholder = r(#"\{\{(?:title|date|time|cursor)\}\}"#)
    static let heading = r(#"^(#{1,6})[ \t]+(.*?)[ \t]*$"#)
    static let quote = r(#"^[ \t]*>[ \t]?"#)
    static let task = r(#"^([ \t]*[-*+][ \t]+)(\[[ xX]\])(?:[ \t]+(.*))?$"#)
    static let list = r(#"^[ \t]*(?:[-*+]|\d+[.)])[ \t]+"#)
    static let code = r(#"(`+)(.+?)\1"#)
    static let image = r(#"!\[[^\]\n]*\]\(wm-img://([A-Za-z0-9]+)\)"#)
    static let audio = r(#"!\[([^\]\n]*)\]\(wm-audio://([A-Za-z0-9]+)\)"#)
    static let wiki = r(#"\[\[([^\[\]\n]+?)\]\]"#)
    static let link = r(#"(?<!!)\[([^\]\n]+)\]\(([^)\s]+)\)"#)
    static let bold = r(#"(\*\*|__)(?=\S)(.+?)(?<=\S)\1"#)
    static let strike = r(#"~~(?=\S)(.+?)(?<=\S)~~"#)
    static let italic = r(#"(?<![*_\w])([*_])(?=[^\s*_])(.+?)(?<=[^\s*_])\1(?![*_\w])"#)
}

private func matches(_ rx: NSRegularExpression, _ s: NSString, _ r: NSRange) -> [NSTextCheckingResult] {
    rx.matches(in: s as String, range: r)
}

/// Style runs in UTF-16 ranges, sorted by location. Overlaps are allowed (bold inside a heading
/// gives two runs). With `range`, only runs touching it: fences are still tracked from the top,
/// but other lines are only parsed inside `range`, so restyling a paragraph stays cheap.
public func markdownRuns(_ text: String, in range: NSRange? = nil) -> [StyleRun] {
    let s = text as NSString
    var out: [StyleRun] = []
    var fence: (open: Fence, start: Int)?
    func block(_ open: (open: Fence, start: Int), to end: Int) -> StyleRun {
        StyleRun(range: NSRange(location: open.start, length: end - open.start),
                 style: .codeBlock(language: open.open.info.isEmpty ? nil : open.open.info))
    }
    var pos = 0
    while pos < s.length {
        var start = 0, end = 0, contentsEnd = 0
        s.getLineStart(&start, end: &end, contentsEnd: &contentsEnd, for: NSRange(location: pos, length: 0))
        let line = NSRange(location: start, length: contentsEnd - start)
        pos = end
        let touches = range.map { NSIntersectionRange($0, NSRange(location: start, length: end - start)).length > 0
            || ($0.length == 0 && $0.location >= start && $0.location <= end) } ?? true
        if let mark = fenceLine(s, line) {
            if let open = fence {
                if mark.closes(open.open) {
                    out.append(StyleRun(range: line, style: .mark))
                    out.append(block(open, to: end))
                    fence = nil
                }
                continue
            }
            fence = (mark, start)
            out.append(StyleRun(range: line, style: .mark))
            continue
        }
        if fence != nil || !touches { continue }
        out += blockRuns(s, line)
    }
    if let fence { out.append(block(fence, to: s.length)) }
    if let range { out = out.filter { NSIntersectionRange($0.range, range).length > 0 || NSLocationInRange(range.location, $0.range) } }
    return out.sorted { $0.range.location < $1.range.location }
}

/// A ``` or ~~~ line. `noteBlocks` reads fences by the same rules.
struct Fence {
    let marker: String, info: String, indent: Int
    let bare: Bool   // only spaces after the marker
    /// Whether this line ends the block that `open` started.
    func closes(_ open: Fence) -> Bool { bare && marker.first == open.marker.first && marker.count >= open.marker.count }
}

func fenceLine(_ s: NSString, _ line: NSRange) -> Fence? {
    guard mayBeFence(s, line), let f = matches(RX.fence, s, line).first else { return nil }
    let marker = s.substring(with: f.range(at: 2)), after = NSMaxRange(f.range(at: 2))
    let rest = s.substring(with: NSRange(location: after, length: NSMaxRange(line) - after))
    // "```npm i``` installs it" is a line with code in it, not a fence.
    if marker.hasPrefix("`"), rest.contains("`") { return nil }
    return Fence(marker: marker, info: s.substring(with: f.range(at: 3)), indent: f.range(at: 1).length,
                 bare: rest.allSatisfy { $0 == " " || $0 == "\t" })
}

/// Cheap pre-check before the fence regex: the line's first non-space character is ` or ~.
private func mayBeFence(_ s: NSString, _ line: NSRange) -> Bool {
    var i = line.location
    while i < NSMaxRange(line), i < line.location + 4 {
        let c = s.character(at: i)
        if c == 32 { i += 1; continue }
        return c == 96 || c == 126
    }
    return false
}

/// The four placeholders in `range`, inside code too: they are filled there as well.
public func placeholderRuns(_ text: String, in range: NSRange) -> [StyleRun] {
    matches(RX.placeholder, text as NSString, range).map { StyleRun(range: $0.range, style: .placeholder) }
}

/// What a click on a run opens: a link's URL, `waymark-note:<title>` for a wiki link, or
/// `waymark-check:<offset>` for a task box. `nil` for runs that aren't clickable.
public func linkURL(for run: StyleRun) -> URL? {
    switch run.style {
    case .link(let url): URL(string: url)
    case .wikiLink(let title):
        URL(string: "waymark-note:" + (title.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? ""))
    case .checkbox: URL(string: "waymark-check:\(run.range.location)")
    default: nil
    }
}

private func blockRuns(_ s: NSString, _ line: NSRange) -> [StyleRun] {
    var out: [StyleRun] = []
    var rest = line
    if let h = matches(RX.heading, s, line).first {
        out.append(StyleRun(range: h.range(at: 1), style: .mark))
        let t = h.range(at: 2)
        if t.length > 0 { out.append(StyleRun(range: t, style: .heading(h.range(at: 1).length))) }
        return out + inlineRuns(s, t)
    }
    if let q = matches(RX.quote, s, line).first {
        out.append(StyleRun(range: q.range, style: .mark))
        rest = NSRange(location: NSMaxRange(q.range), length: NSMaxRange(line) - NSMaxRange(q.range))
        if rest.length > 0 { out.append(StyleRun(range: rest, style: .quote)) }
    }
    if let t = matches(RX.task, s, rest).first {
        out.append(StyleRun(range: t.range(at: 1), style: .mark))
        let box = t.range(at: 2)
        let checked = s.substring(with: box).lowercased() == "[x]"
        out.append(StyleRun(range: box, style: .checkbox(checked: checked)))
        let body = t.range(at: 3)
        guard body.location != NSNotFound else { return out }
        if checked, body.length > 0 { out.append(StyleRun(range: body, style: .done)) }
        return out + inlineRuns(s, body)
    }
    if let l = matches(RX.list, s, rest).first {
        out.append(StyleRun(range: l.range, style: .mark))
        rest = NSRange(location: NSMaxRange(l.range), length: NSMaxRange(rest) - NSMaxRange(l.range))
    }
    return out + inlineRuns(s, rest)
}

/// The inline runs of one stretch of a line, such as a table cell, sorted by location.
public func inlineRuns(_ text: String, in range: NSRange) -> [StyleRun] {
    inlineRuns(text as NSString, range).sorted { $0.range.location < $1.range.location }
}

private func inlineRuns(_ s: NSString, _ r: NSRange) -> [StyleRun] {
    guard r.length > 0 else { return [] }
    var out: [StyleRun] = []
    var taken: [NSRange] = []   // code spans, links and images: emphasis inside them is skipped
    var formulas: [NSRange] = []   // a link or emphasis around a whole formula stays; one whose marks it crosses is dropped
    func free(_ x: NSRange) -> Bool { !taken.contains { NSIntersectionRange($0, x).length > 0 } }
    func free(_ m: NSTextCheckingResult, inner: Int) -> Bool {
        let i = m.range(at: inner)
        return free(m.range) && !formulas.contains {
            NSIntersectionRange($0, m.range).length > 0 && NSIntersectionRange($0, i) != $0
        }
    }
    func marks(_ m: NSTextCheckingResult, inner: Int, style: MDStyle) {
        let all = m.range, i = m.range(at: inner)
        out.append(StyleRun(range: NSRange(location: all.location, length: i.location - all.location), style: .mark))
        out.append(StyleRun(range: i, style: style))
        out.append(StyleRun(range: NSRange(location: NSMaxRange(i), length: NSMaxRange(all) - NSMaxRange(i)), style: .mark))
    }
    for m in matches(RX.code, s, r) {
        marks(m, inner: 2, style: .code); taken.append(m.range)
    }
    for m in matches(RX.image, s, r) where free(m.range) {
        out.append(StyleRun(range: m.range, style: .image(hash: s.substring(with: m.range(at: 1))))); taken.append(m.range)
    }
    for m in matches(RX.audio, s, r) where free(m.range) {
        let style = MDStyle.audio(hash: s.substring(with: m.range(at: 2)), name: s.substring(with: m.range(at: 1)))
        out.append(StyleRun(range: m.range, style: style)); taken.append(m.range)
    }
    // A `$` in a link's address is part of the address, not the start of a formula.
    let addresses = matches(RX.link, s, r).filter { free($0.range) }.map {
        NSRange(location: NSMaxRange($0.range(at: 1)), length: NSMaxRange($0.range) - NSMaxRange($0.range(at: 1)))
    }
    for m in matches(RX.math, s, r) where free(m.range) && !addresses.contains(where: { NSLocationInRange(m.range.location, $0) }) {
        marks(m, inner: 1, style: .math(tex: s.substring(with: m.range(at: 1)))); formulas.append(m.range)
    }
    for m in matches(RX.wiki, s, r) where free(m, inner: 1) {
        marks(m, inner: 1, style: .wikiLink(title: s.substring(with: m.range(at: 1)))); taken.append(m.range)
    }
    for m in matches(RX.link, s, r) where free(m, inner: 1) {
        marks(m, inner: 1, style: .link(url: s.substring(with: m.range(at: 2)))); taken.append(m.range)
    }
    for m in matches(RX.bold, s, r) where free(m, inner: 2) { marks(m, inner: 2, style: .bold) }
    for m in matches(RX.strike, s, r) where free(m, inner: 1) { marks(m, inner: 1, style: .strike) }
    for m in matches(RX.italic, s, r) where free(m, inner: 2) { marks(m, inner: 2, style: .italic) }
    return out
}

/// The UTF-16 range to restyle after an edit: the paragraph(s) touching `edited` (a range in
/// `new`), or the whole text when the edit touched a ``` / ~~~ line, which restyles everything below.
public func restyleRange(old: String, new: String, edited: NSRange) -> NSRange {
    let o = old as NSString, n = new as NSString
    let all = NSRange(location: 0, length: n.length)
    let e = NSIntersectionRange(edited, all).location == NSNotFound ? NSRange(location: n.length, length: 0) : clamp(edited, n.length)
    let oldLen = max(0, e.length - (n.length - o.length))
    let oe = clamp(NSRange(location: e.location, length: oldLen), o.length)
    func touchesFence(_ s: NSString, _ r: NSRange) -> Bool {
        let p = s.lineRange(for: r)
        let t = s.substring(with: p)
        return t.contains("```") || t.contains("~~~")
    }
    if touchesFence(n, e) || touchesFence(o, oe) { return all }
    // With the character after it: behind a new line break that is another paragraph, which was part of this one.
    return n.paragraphRange(for: clamp(NSRange(location: e.location, length: e.length + 1), n.length))
}

/// The same lines in order, none twice. Each range costs a look at the whole note (the fences above
/// it), so instead of many it is all of the note, once.
public func restyleRanges(_ ranges: [NSRange], length: Int) -> [NSRange] {
    let out = ranges.map { clamp($0, length) }.filter { $0.length > 0 }.sorted { $0.location < $1.location }.reduce(into: [NSRange]()) { out, r in
        if let last = out.last, r.location <= NSMaxRange(last) { out[out.count - 1] = NSUnionRange(last, r) } else { out.append(r) }
    }
    return out.count > 20 ? [NSRange(location: 0, length: length)] : out
}

private func clamp(_ r: NSRange, _ len: Int) -> NSRange {
    let loc = min(max(0, r.location), len)
    return NSRange(location: loc, length: min(r.length, len - loc))
}
