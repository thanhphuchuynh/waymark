#if os(macOS)
import AppKit

/// A line of a text view that stays where it is in the window while lines above it get another height.
@MainActor public struct LinePlace {
    private var line: Int
    private let y: CGFloat

    /// The line at `offset`, if any of its paragraph is in sight, else the caret's while the text has the focus, else the
    /// first in sight. The line at `offset` comes into the window if it is above: a tall picture opens at its top.
    public init?(in tv: NSTextView, at offset: Int? = nil) {
        let seen = tv.visibleRect, caret = tv.window?.firstResponder === tv ? tv.selectedRange() : nil
        // Before all else, and no line is asked for that isn't in sight: layout there changes the heights that
        // TextKit estimates, and with them what is in sight.
        guard let first = tv.line(at: seen.minY + 1), let top = tv.top(of: first.location) else { return nil }
        let end = tv.end(from: first.location, above: seen.maxY)
        for at in [offset, caret?.location, caret.map(NSMaxRange)].compactMap({ $0 }) {
            guard first.location <= at, at <= end, let y = tv.top(of: at), seen.minY <= y || at == offset, y < seen.maxY else { continue }
            (line, self.y) = (at, max(0, y - seen.minY))
            return
        }
        (line, y) = (first.location, top - seen.minY)
    }

    /// The text at `old` in `text` became `new`: the line that is held moves along when it is below. When it is inside,
    /// as when an agent changed something above it and below it, it goes where `new` has the same words, if they stand
    /// once in both: of a text that stood twice, the one that is left can be the other. Else, with as many lines as
    /// before, as when links change, it is still the same one.
    /// The note's first line stays the first: what comes in above it shows.
    public mutating func moved(_ old: NSRange, to insert: String, in text: String) {
        let new = insert as NSString, end = NSMaxRange(old)
        if end <= line {
            if line > 0 { line += new.length - old.length }
        } else if old.location < line {
            let words = (text as NSString).substring(with: NSRange(location: line, length: min(80, end - line)))
            func only(in text: NSString, _ range: NSRange) -> Int? {
                let found = text.range(of: words, options: .literal, range: range)
                return found.location != NSNotFound && found == text.range(of: words, options: [.literal, .backwards], range: range) ? found.location : nil
            }
            func breaks(_ text: NSString) -> Int { units(text).count { $0 == 10 } }
            if only(in: text as NSString, old) != nil, let at = only(in: new, NSRange(location: 0, length: new.length)) {
                line = old.location + at
            } else if case let was = text as NSString, breaks(was.substring(with: old) as NSString) == breaks(new) {
                line = movedCaret(line, past: TextEdit(from: UInt32(old.location), to: UInt32(end), insert: insert), from: text,
                                  to: was.replacingCharacters(in: old, with: insert))
            }
        }
    }

    /// After the layout: scrolls so that the line is where it was.
    public func restore(in tv: NSTextView) {
        // AppKit asks this a moment later (Writing Tools), also when the caret is far away. Laid out only then, its line
        // would change the heights above the window, and the text would move.
        _ = tv.firstRect(forCharacterRange: NSRange(location: tv.selectedRange().location, length: 0), actualRange: nil)
        for _ in 0..<5 {
            // So does the next layout, which asks what is at the top of the window: that lays out lines above it.
            _ = tv.line(at: tv.visibleRect.minY)
            tv.layOut(from: line, height: tv.visibleRect.height - y)
            guard let now = tv.top(of: line) else { return }
            let isThere = abs(now - y - tv.visibleRect.minY) < 0.5
            if !isThere {
                if now - y + tv.visibleRect.height > tv.frame.height { tv.sizeToFit() }   // it hasn't grown yet
                tv.scroll(NSPoint(x: tv.visibleRect.minX, y: now - y))
            }
            // Also when it is: the window can still show what it had at this height before.
            tv.textLayoutManager?.textViewportLayoutController.layoutViewport()
            if isThere, let now = tv.top(of: line), abs(now - y - tv.visibleRect.minY) < 0.5 { return }
        }
    }
}

extension NSTextView {
    /// The text of the line at a height of the view.
    public func line(at y: CGFloat) -> NSRange? {
        let y = max(0, y - textContainerOrigin.y)
        guard let layout = textLayoutManager, let content = layout.textContentManager, let f = layout.textLayoutFragment(for: CGPoint(x: 0, y: y)),
              let line = f.textLineFragments.last(where: { f.layoutFragmentFrame.minY + $0.typographicBounds.minY <= y }) ?? f.textLineFragments.first else { return nil }
        let start = content.offset(from: content.documentRange.location, to: f.rangeInElement.location)
        return NSRange(location: start + line.characterRange.location, length: line.characterRange.length)
    }

    /// The end of the paragraph at a height of the view, counted from the line at `offset` on; `.max` below the text.
    /// Not with `line(at:)`: when an undo has just made the text much shorter, TextKit looks for such a height forever.
    func end(from offset: Int, above y: CGFloat) -> Int {
        guard let layout = textLayoutManager, let content = layout.textContentManager,
              let start = content.location(content.documentRange.location, offsetBy: offset) else { return .max }
        var end = Int.max
        layout.enumerateTextLayoutFragments(from: start, options: .ensuresLayout) { f in
            guard f.layoutFragmentFrame.maxY + textContainerOrigin.y > y else { return true }
            end = content.offset(from: content.documentRange.location, to: f.rangeInElement.endLocation)
            return false
        }
        return end
    }

    /// Lays out the text from the line at `offset` on, as far as `height`, line under line. By itself TextKit lays out
    /// what is in the window, where it guesses that to be: lines above it that get their height later overlap it.
    func layOut(from offset: Int, height: CGFloat) {
        guard let layout = textLayoutManager, let content = layout.textContentManager,
              let start = content.location(content.documentRange.location, offsetBy: offset) else { return }
        for _ in 0..<2 {
            guard let top = top(of: offset) else { return }
            var bottom: CGFloat?, end = start, joined = true
            layout.enumerateTextLayoutFragments(from: start, options: .ensuresLayout) { f in
                if let bottom, abs(f.layoutFragmentFrame.minY - bottom) >= 0.5 { joined = false }
                (bottom, end) = (f.layoutFragmentFrame.maxY, f.rangeInElement.endLocation)
                return bottom! + textContainerOrigin.y < top + height
            }
            guard !joined, let range = NSTextRange(location: start, end: end) else { return }
            layout.invalidateLayout(for: range)
        }
    }

    /// The top of the line at `offset`, in the view.
    func top(of offset: Int) -> CGFloat? {
        guard let layout = textLayoutManager, let content = layout.textContentManager,
              let at = content.location(content.documentRange.location, offsetBy: offset) else { return nil }
        layout.ensureLayout(for: NSTextRange(location: at))
        // The empty last line is in the paragraph before it.
        guard let f = layout.textLayoutFragment(for: at) ?? content.location(at, offsetBy: -1).flatMap(layout.textLayoutFragment(for:)) else { return nil }
        let i = offset - content.offset(from: content.documentRange.location, to: f.rangeInElement.location)
        let line = f.textLineFragments.last { $0.characterRange.location <= i }
        return f.layoutFragmentFrame.minY + (line?.typographicBounds.minY ?? 0) + textContainerOrigin.y
    }
}
#endif
