#if os(macOS)
import AppKit
import Testing
@testable import WaymarkKit

/// A text view that sets the look of what changed, in a window nobody sees.
@MainActor private final class Styled {
    let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 400, height: 300), styleMask: [.borderless], backing: .buffered, defer: true)
    let tv = NSTextView(usingTextLayoutManager: true)
    let edited = EditedRange()
    private var last = ""
    var undo: UndoManager { tv.undoManager! }

    init(_ text: String) {
        window.isReleasedWhenClosed = false
        window.contentView = tv
        tv.isRichText = false
        tv.allowsUndo = true
        tv.string = text
        last = text
        style(NSRange(location: 0, length: (text as NSString).length))
        tv.textStorage!.delegate = edited
    }

    /// The next turn of the main loop: the undo group closes, and what changed gets its look.
    func turn() {
        RunLoop.main.run(until: .now + 0.005)
        if let r = edited.take() { style(restyleRange(old: last, new: tv.string, edited: r)) }
        last = tv.string
    }
    func style(_ range: NSRange) {
        let storage = tv.textStorage!
        storage.setAttributes([.font: NSFont.systemFont(ofSize: 15)], range: range)
        for run in markdownRuns(tv.string, in: range) {
            let r = NSIntersectionRange(run.range, range)
            if r.length > 0 { storage.addAttribute(.toolTip, value: "\(run.style)", range: r) }
        }
    }
    func edit(_ location: Int, _ length: Int, _ insert: String) {
        tv.setSelectedRange(NSRange(location: location, length: length))
        tv.insertText(insert, replacementRange: NSRange(location: NSNotFound, length: 0))
    }
    var look: NSAttributedString { NSAttributedString(attributedString: tv.textStorage!) }
}

@MainActor @Test(arguments: [
    (13, 0, "# "), (0, 0, "```\n"), (13, 0, "~~~\n"), (18, 0, "\n"), (12, 1, ""), (25, 0, "**"), (0, 34, "```\n# x"), (13, 0, "- [ ] "),
]) func undoAndRedoGiveBackTheLookToo(location: Int, length: Int, insert: String) {
    let page = Styled("First *line*\nSome **bold** words\nlast")
    let before = page.look
    page.edit(location, length, insert)
    page.turn()
    let after = page.look
    #expect(after == Styled(page.tv.string).look && after != before)
    page.undo.undo()
    page.turn()
    #expect(page.look == before)
    page.undo.redo()
    page.turn()
    #expect(page.look == after)
}

@MainActor @Test func editsInOneTurnAreOneRange() {
    let storage = NSTextStorage(string: "0123456789"), edited = EditedRange()
    storage.delegate = edited
    func replace(_ location: Int, _ length: Int, _ with: String) { storage.replaceCharacters(in: NSRange(location: location, length: length), with: with) }
    #expect(edited.isEmpty)
    storage.addAttribute(.kern, value: 1, range: NSRange(location: 0, length: 3))
    #expect(edited.isEmpty)   // only a look
    replace(8, 1, "xy")
    replace(2, 0, "abc")      // before it: the first one moves
    #expect(storage.string == "01abc234567xy9")
    #expect(edited.take() == NSRange(location: 2, length: 11))
    #expect(edited.isEmpty)
    replace(2, 6, "")
    replace(5, 0, "!")
    #expect(storage.string == "01567!xy9" && edited.take() == NSRange(location: 2, length: 4))
    replace(1, 6, "-----")    // in the middle of the one before
    replace(3, 1, "")
    #expect(storage.string == "0----y9" && edited.take() == NSRange(location: 1, length: 4))
}
#endif
