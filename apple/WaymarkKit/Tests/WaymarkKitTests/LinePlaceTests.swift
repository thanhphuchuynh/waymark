#if os(macOS)
import AppKit
import Testing
@testable import WaymarkKit

/// A long text that wraps, in a window nobody sees.
@MainActor private final class Page {
    let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 600, height: 500), styleMask: [.borderless], backing: .buffered, defer: true)
    let tv = NSTextView(usingTextLayoutManager: true)
    let scroll = NSScrollView(frame: NSRect(x: 0, y: 0, width: 600, height: 500))
    var layout: NSTextLayoutManager { tv.textLayoutManager! }

    init(lines: Int) {
        window.isReleasedWhenClosed = false
        tv.isVerticallyResizable = true
        tv.autoresizingMask = .width
        tv.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: .greatestFiniteMagnitude)
        tv.textContainer!.widthTracksTextView = true
        tv.frame = scroll.bounds
        scroll.documentView = tv
        window.contentView = scroll
        tv.string = (0..<lines).map { "\($0): " + String(repeating: "words to wrap ", count: $0 % 7 * 4) }.joined(separator: "\n")
        tv.font = .systemFont(ofSize: 15)
        window.makeFirstResponder(tv)
        tv.setSelectedRange(NSRange())
        show()
    }

    func show() {
        scroll.layoutSubtreeIfNeeded()
        layout.textViewportLayoutController.layoutViewport()
        tv.sizeToFit()
    }
    func start(_ line: Int) -> Int { (tv.string as NSString).range(of: "\n\(line): ").location + 1 }
    func scroll(to line: Int, below: CGFloat = 0) {
        for _ in 0..<5 { tv.scroll(NSPoint(x: 0, y: tv.top(of: start(line))! - below)); show() }
    }
    /// Where a line is in the window. Without laying it out: what isn't in sight has no place.
    func y(_ line: Int) -> CGFloat? {
        var out: CGFloat?
        layout.enumerateTextLayoutFragments(from: layout.textViewportLayoutController.viewportRange?.location) { f in
            guard f.state == .layoutAvailable, f.layoutFragmentFrame.minY + tv.textContainerOrigin.y < tv.visibleRect.maxY else { return false }
            let at = layout.textContentManager!.offset(from: layout.documentRange.location, to: f.rangeInElement.location)
            if at == start(line) { out = f.layoutFragmentFrame.minY + tv.textContainerOrigin.y - tv.visibleRect.minY }
            return out == nil
        }
        return out
    }
    /// The text gets another look, all of it: heights are estimated anew.
    func restyle() {
        tv.textStorage!.setAttributes([.font: NSFont.systemFont(ofSize: 15), .foregroundColor: NSColor.red], range: NSRange(location: 0, length: tv.textStorage!.length))
        for (line, height) in rooms { room(height, under: line) }
    }
    /// Lines with room under them, as that of a closed diagram.
    var rooms: [Int: CGFloat] = [:]
    private func room(_ height: CGFloat, under line: Int) {
        let p = NSMutableParagraphStyle()
        p.paragraphSpacing = height
        tv.textStorage!.addAttribute(.paragraphStyle, value: p, range: (tv.string as NSString).paragraphRange(for: NSRange(location: start(line), length: 0)))
    }
    /// The window shows the text line under line, from its top to its bottom.
    var isWhole: Bool {
        var last: CGFloat?, joined = true, first: CGFloat?
        layout.enumerateTextLayoutFragments(from: layout.textViewportLayoutController.viewportRange?.location) { f in
            guard f.state == .layoutAvailable else { return false }
            if let last, abs(f.layoutFragmentFrame.minY - last) >= 0.5 { joined = false }
            (first, last) = (first ?? f.layoutFragmentFrame.minY, f.layoutFragmentFrame.maxY)
            return last! < tv.visibleRect.maxY
        }
        guard let first, let last else { return false }
        return joined && first <= tv.visibleRect.minY && last >= tv.visibleRect.maxY - tv.textContainerOrigin.y
    }
}

@MainActor private func isNear(_ a: CGFloat?, _ b: CGFloat) -> Bool { a.map { abs($0 - b) < 1 } ?? false }

@MainActor @Test(arguments: [430, 860, 2900]) func theFirstLineInSightKeepsItsPlaceWhileTheCaretIsFarAway(lines: Int) {
    let page = Page(lines: lines), line = lines / 3
    page.scroll(to: line)
    #expect(isNear(page.y(line), 0) && page.isWhole)
    // From the second time on the caret's line has no layout.
    for _ in 0..<4 {
        let place = LinePlace(in: page.tv)
        page.restyle()
        page.show()
        place?.restore(in: page.tv)
        #expect(isNear(page.y(line), 0))
        // AppKit asks where the caret is a little later.
        _ = page.tv.firstRect(forCharacterRange: NSRange(), actualRange: nil)
        page.show()
        #expect(isNear(page.y(line), 0))
    }
}

@MainActor @Test(arguments: [430, 860, 2900]) func resizingKeepsTheFirstLineInSight(lines: Int) {
    let page = Page(lines: lines), line = lines / 3
    page.scroll(to: line)
    // One place for all of it: made anew for each step, it is that of whatever line came there.
    let place = LinePlace(in: page.tv)
    for step in 1...20 {
        page.scroll.setFrameSize(NSSize(width: 600 - 9.5 * Double(step), height: 500))
        page.show()
        place?.restore(in: page.tv)
        #expect(isNear(page.y(line), 0))
    }
}

@MainActor @Test(arguments: [700, 1200, 2000] as [CGFloat], [150, 400, 600] as [CGFloat]) func insideABlockTallerThanTheWindow(height: CGFloat, above: CGFloat) {
    let page = Page(lines: 860)
    page.rooms[301] = height
    page.restyle()
    page.scroll(to: 301, below: -above)
    let y = page.tv.top(of: page.start(301))! - page.tv.visibleRect.minY
    #expect(isNear(y, -above) && page.isWhole)
    // Another look: the block stays where it is, and nothing else comes there.
    for _ in 0..<3 {
        let place = LinePlace(in: page.tv)
        page.restyle()
        page.show()
        place?.restore(in: page.tv)
        #expect(isNear(page.tv.top(of: page.start(301))! - page.tv.visibleRect.minY, y) && page.isWhole)
    }
    // A click opens it, and its text is at the top: that comes into the window.
    let place = LinePlace(in: page.tv, at: page.tv.line(at: page.tv.visibleRect.minY + 50)?.location)
    page.rooms[301] = height + 200
    page.restyle()
    page.show()
    place?.restore(in: page.tv)
    #expect(isNear(page.y(301), 0) && page.isWhole)
}

@MainActor @Test(arguments: [400, 1200] as [CGFloat]) func aBlockThatClosesRightAboveKeepsTheCaretInSight(height: CGFloat) {
    let page = Page(lines: 430)
    page.rooms[38] = 400   // a picture
    page.restyle()
    page.show()
    page.tv.setSelectedRange(NSRange(location: page.start(41), length: 0))
    page.scroll(to: 41, below: 470)
    let place = LinePlace(in: page.tv)
    // The block gets its height in the last layout, when the caret's line is in its place already.
    page.rooms[40] = height
    page.restyle()
    page.show()
    place?.restore(in: page.tv)
    #expect(isNear(page.y(41), 470))
    page.show()
    #expect(isNear(page.y(41), 470) && page.isWhole)
}
#endif
