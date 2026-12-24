import Foundation

/// An edit to apply to the editor's text and the selection to set after it (UTF-16).
public struct TextCommand: Equatable, Sendable {
    public let edit: TextEdit
    public let selection: NSRange
    init(_ r: NSRange, _ insert: String, _ selection: NSRange) {
        edit = TextEdit(from: UInt32(r.location), to: UInt32(NSMaxRange(r)), insert: insert)
        self.selection = selection
    }
}

private func rx(_ p: String) -> NSRegularExpression { try! NSRegularExpression(pattern: p) }
private let listItem = rx(#"^[ \t]*(?:[-*+]|\d+[.)])[ \t]"#)
private let taskItem = rx(#"^([ \t]*)[-*+][ \t]+\[([ xX])\][ \t]*"#)
private let bullet = rx(#"^([ \t]*)[-*+][ \t]+"#)
private let indentRx = rx(#"^[ \t]*"#)
private let headingRx = rx(#"^(#{1,6})[ \t]+"#)

private func first(_ r: NSRegularExpression, _ s: String) -> NSTextCheckingResult? {
    r.firstMatch(in: s, range: NSRange(location: 0, length: (s as NSString).length))
}

/// The selected lines' range, without the last line's line break.
private func lines(_ s: NSString, _ sel: NSRange) -> NSRange {
    var start = 0, contentsEnd = 0
    s.getLineStart(&start, end: nil, contentsEnd: nil, for: NSRange(location: sel.location, length: 0))
    s.getLineStart(nil, end: nil, contentsEnd: &contentsEnd, for: NSRange(location: NSMaxRange(sel), length: 0))
    return NSRange(location: start, length: max(0, contentsEnd - start))
}

/// Tab / Shift-Tab on list items. `nil` when no selected line is a list item (Tab is not ours).
public func indentList(_ text: String, selection: NSRange, tabSize: Int = 2, outdent: Bool) -> TextCommand? {
    let s = text as NSString
    let block = lines(s, selection)
    let parts = s.substring(with: block).components(separatedBy: "\n")
    guard parts.contains(where: { first(listItem, $0) != nil }) else { return nil }
    var deltas: [Int] = []
    let out = parts.map { line -> String in
        guard first(listItem, line) != nil else { deltas.append(0); return line }
        if !outdent { deltas.append(tabSize); return String(repeating: " ", count: tabSize) + line }
        let lead = line.prefix { $0 == " " }.count
        let cut = line.hasPrefix("\t") ? 1 : min(lead, tabSize)
        deltas.append(-cut)
        return String(line.dropFirst(cut))
    }
    let total = deltas.reduce(0, +), d0 = deltas.first ?? 0
    let loc = max(block.location, selection.location + d0)
    return TextCommand(block, out.joined(separator: "\n"),
                       NSRange(location: loc, length: max(0, selection.length + total - d0)))
}

/// Ticks or unticks the task box that `offset` falls inside.
public func toggleCheckbox(_ text: String, at offset: Int) -> TextCommand? {
    let s = text as NSString
    let line = lines(s, NSRange(location: offset, length: 0))
    guard let m = taskItem.firstMatch(in: text, range: line) else { return nil }
    let mark = m.range(at: 2)   // the character inside the brackets
    guard offset >= mark.location - 1, offset <= NSMaxRange(mark) + 1 else { return nil }
    let checked = s.substring(with: mark) != " "
    return TextCommand(mark, checked ? " " : "x", NSRange(location: offset, length: 0))
}

/// ⇧⌘L: makes the line a task, or makes a task a plain line again.
public func toggleTask(_ text: String, selection: NSRange) -> TextCommand {
    replacingLinePrefix(text, selection) { content in
        if let m = first(taskItem, content) { return (m.range, (content as NSString).substring(with: m.range(at: 1))) }
        if let m = first(bullet, content) { return (m.range, (content as NSString).substring(with: m.range(at: 1)) + "- [ ] ") }
        return (NSRange(location: first(indentRx, content)!.range.length, length: 0), "- [ ] ")
    }
}

/// The phone's List button: makes the line a bullet (a task becomes one), or a bullet a plain line.
public func toggleList(_ text: String, selection: NSRange) -> TextCommand {
    replacingLinePrefix(text, selection) { content in
        if let m = first(taskItem, content) { return (m.range, (content as NSString).substring(with: m.range(at: 1)) + "- ") }
        if let m = first(bullet, content) { return (m.range, (content as NSString).substring(with: m.range(at: 1))) }
        return (NSRange(location: first(indentRx, content)!.range.length, length: 0), "- ")
    }
}

/// Replaces part of the selection's first line (`pick` gives the range in the line and its replacement),
/// shifting the selection with it.
private func replacingLinePrefix(_ text: String, _ selection: NSRange, _ pick: (String) -> (NSRange, String)) -> TextCommand {
    let s = text as NSString
    let line = lines(s, NSRange(location: selection.location, length: 0))
    let (old, insert) = pick(s.substring(with: line))
    let r = NSRange(location: line.location + old.location, length: old.length)
    let delta = (insert as NSString).length - old.length
    return TextCommand(r, insert, NSRange(location: max(line.location, selection.location + delta), length: selection.length))
}

/// ⌘B / ⌘I / ⌘E: wraps the selection in `marker`, or unwraps it if it's already wrapped.
public func wrap(_ text: String, selection: NSRange, marker: String) -> TextCommand {
    let s = text as NSString, m = (marker as NSString).length
    let sel = s.substring(with: selection)
    if selection.location >= m, NSMaxRange(selection) + m <= s.length,
       s.substring(with: NSRange(location: selection.location - m, length: m)) == marker,
       s.substring(with: NSRange(location: NSMaxRange(selection), length: m)) == marker {
        return TextCommand(NSRange(location: selection.location - m, length: selection.length + 2 * m), sel,
                           NSRange(location: selection.location - m, length: selection.length))
    }
    return TextCommand(selection, marker + sel + marker, NSRange(location: selection.location + m, length: selection.length))
}

/// ⌘1–⌘3: sets the line's heading level; the same level again makes it plain text.
public func setHeading(_ text: String, selection: NSRange, level: Int) -> TextCommand {
    let s = text as NSString
    let line = lines(s, NSRange(location: selection.location, length: 0))
    let content = s.substring(with: line)
    let m = first(headingRx, content)
    let had = m?.range(at: 1).length ?? 0
    let old = NSRange(location: line.location, length: m?.range.length ?? 0)
    let insert = had == level ? "" : String(repeating: "#", count: level) + " "
    let delta = (insert as NSString).length - old.length
    return TextCommand(old, insert, NSRange(location: max(line.location, selection.location + delta), length: selection.length))
}

/// ⌘K: "[selection](url)" with "url" selected, ready to type over.
public func makeLink(_ text: String, selection: NSRange) -> TextCommand {
    let sel = (text as NSString).substring(with: selection)
    return TextCommand(selection, "[\(sel)](url)",
                       NSRange(location: selection.location + (sel as NSString).length + 3, length: 3))
}

/// The title typed so far after an unclosed "[[" on the cursor's line, for completion.
public func wikiPrefix(_ text: String, cursor: Int) -> NSRange? {
    let s = text as NSString
    guard cursor <= s.length else { return nil }
    let start = s.lineRange(for: NSRange(location: cursor, length: 0)).location
    let before = NSRange(location: start, length: cursor - start)
    let open = s.range(of: "[[", options: .backwards, range: before)
    guard open.location != NSNotFound else { return nil }
    let after = NSRange(location: NSMaxRange(open), length: cursor - NSMaxRange(open))
    guard s.range(of: "]]", range: after).location == NSNotFound,
          s.range(of: "[", range: after).location == NSNotFound else { return nil }
    return after
}
