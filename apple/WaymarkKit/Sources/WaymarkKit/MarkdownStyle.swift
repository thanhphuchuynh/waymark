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
}

public struct StyleRun: Equatable, Sendable {
    public let range: NSRange
    public let style: MDStyle
    public init(range: NSRange, style: MDStyle) { self.range = range; self.style = style }
}

private enum RX {
    static func r(_ p: String) -> NSRegularExpression { try! NSRegularExpression(pattern: p) }
    static let fence = r(#"^ {0,3}(`{3,}|~{3,})[ \t]*([\w+#.-]*)"#)
    static let heading = r(#"^(#{1,6})[ \t]+(.*?)[ \t]*$"#)
    static let quote = r(#"^[ \t]*>[ \t]?"#)
    static let task = r(#"^([ \t]*[-*+][ \t]+)(\[[ xX]\])(?:[ \t]+(.*))?$"#)
    static let list = r(#"^[ \t]*(?:[-*+]|\d+[.)])[ \t]+"#)
    static let code = r(#"(`+)(.+?)\1"#)
    static let image = r(#"!\[[^\]\n]*\]\(wm-img://([A-Za-z0-9]+)\)"#)
    static let wiki = r(#"\[\[([^\[\]\n]+?)\]\]"#)
    static let link = r(#"(?<!!)\[([^\]\n]+)\]\(([^)\s]+)\)"#)
    static let bold = r(#"(\*\*|__)(?=\S)(.+?)(?<=\S)\1"#)
    static let strike = r(#"~~(?=\S)(.+?)(?<=\S)~~"#)
    static let italic = r(#"(?<![*_\w])([*_])(?=[^\s*_])(.+?)(?<=[^\s*_])\1(?![*_\w])"#)
}

private func matches(_ rx: NSRegularExpression, _ s: NSString, _ r: NSRange) -> [NSTextCheckingResult] {
    rx.matches(in: s as String, range: r)
}

/// Style runs for a whole note, in UTF-16 ranges, sorted by location. Overlaps are allowed
/// (bold inside a heading gives two runs).
public func markdownRuns(_ text: String) -> [StyleRun] {
    let s = text as NSString
    var out: [StyleRun] = []
    var fenceStart: Int?, fenceMarker = "", fenceLang: String?
    var pos = 0
    while pos < s.length {
        var start = 0, end = 0, contentsEnd = 0
        s.getLineStart(&start, end: &end, contentsEnd: &contentsEnd, for: NSRange(location: pos, length: 0))
        let line = NSRange(location: start, length: contentsEnd - start)
        pos = end
        if let f = matches(RX.fence, s, line).first {
            let marker = s.substring(with: f.range(at: 1))
            if let open = fenceStart {
                if marker.first == fenceMarker.first, marker.count >= fenceMarker.count {
                    out.append(StyleRun(range: line, style: .mark))
                    out.append(StyleRun(range: NSRange(location: open, length: end - open), style: .codeBlock(language: fenceLang)))
                    fenceStart = nil
                }
                continue
            }
            fenceStart = start; fenceMarker = marker
            let lang = s.substring(with: f.range(at: 2))
            fenceLang = lang.isEmpty ? nil : lang
            out.append(StyleRun(range: line, style: .mark))
            continue
        }
        if fenceStart != nil { continue }
        out += blockRuns(s, line)
    }
    if let open = fenceStart {
        out.append(StyleRun(range: NSRange(location: open, length: s.length - open), style: .codeBlock(language: fenceLang)))
    }
    return out.sorted { $0.range.location < $1.range.location }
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

private func inlineRuns(_ s: NSString, _ r: NSRange) -> [StyleRun] {
    guard r.length > 0 else { return [] }
    var out: [StyleRun] = []
    var taken: [NSRange] = []   // code spans, links and images: emphasis inside them is skipped
    func free(_ x: NSRange) -> Bool { !taken.contains { NSIntersectionRange($0, x).length > 0 } }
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
    for m in matches(RX.wiki, s, r) where free(m.range) {
        marks(m, inner: 1, style: .wikiLink(title: s.substring(with: m.range(at: 1)))); taken.append(m.range)
    }
    for m in matches(RX.link, s, r) where free(m.range) {
        marks(m, inner: 1, style: .link(url: s.substring(with: m.range(at: 2)))); taken.append(m.range)
    }
    for m in matches(RX.bold, s, r) where free(m.range) { marks(m, inner: 2, style: .bold) }
    for m in matches(RX.strike, s, r) where free(m.range) { marks(m, inner: 1, style: .strike) }
    for m in matches(RX.italic, s, r) where free(m.range) { marks(m, inner: 2, style: .italic) }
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
    return n.paragraphRange(for: e)
}

private func clamp(_ r: NSRange, _ len: Int) -> NSRange {
    let loc = min(max(0, r.location), len)
    return NSRange(location: loc, length: min(r.length, len - loc))
}
