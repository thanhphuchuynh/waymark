#if os(macOS)
import AppKit
import Testing
@testable import WaymarkKit

/// A text view with the table keys, in a window nobody sees.
@MainActor private final class Note: NSObject, NSTextViewDelegate {
    let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 400, height: 300), styleMask: [.borderless], backing: .buffered, defer: true)
    let tv = NSTextView(usingTextLayoutManager: true)
    var changes = 0
    var undo: UndoManager { tv.undoManager! }
    /// The text with the caret in it.
    var shown: String { (tv.string as NSString).replacingCharacters(in: NSRange(location: tv.selectedRange().location, length: 0), with: "‸") }

    init(_ text: String) {
        super.init()
        let at = (text as NSString).range(of: "‸")
        window.isReleasedWhenClosed = false
        window.contentView = tv
        tv.isRichText = false
        tv.allowsUndo = true
        tv.string = (text as NSString).replacingCharacters(in: at, with: "")
        tv.setSelectedRange(NSRange(location: at.location, length: 0))
        tv.delegate = self
    }

    func textView(_ tv: NSTextView, doCommandBy key: Selector) -> Bool { tableKey(key, in: tv) }
    func textDidChange(_ n: Notification) { changes += 1 }

    /// The end of an event: its undo group closes.
    func turn() { AppLoop([]) }
    func type(_ s: String) { tv.insertText(s, replacementRange: NSRange(location: NSNotFound, length: 0)); turn() }
    func press(_ key: Selector) { tv.doCommand(by: key); turn() }
}

private let tab = #selector(NSResponder.insertTab(_:)), backtab = #selector(NSResponder.insertBacktab(_:)), enter = #selector(NSResponder.insertNewline(_:))
private let table = "| a | b |\n|---|---|\n| 1 | 2 |"

@MainActor @Test func movingThroughATableChangesNothing() {
    let n = Note("x\n\n| a‸ | b |\n|---|---|\n| 1 | 2 |\n\ny")
    var seen: [String] = []
    for key in [tab, tab, tab, backtab, backtab, backtab, backtab] {
        n.press(key)
        seen.append((n.tv.string as NSString).substring(with: NSRange(location: n.tv.selectedRange().location - 1, length: 1)))
    }
    // ⇧Tab in the first cell stays there: it never leaves the text.
    #expect(seen == ["b", "1", "2", "1", "b", "a", "a"])
    #expect(n.tv.string == "x\n\n\(table)\n\ny")
    #expect(n.changes == 0 && !n.undo.canUndo)
}

@MainActor @Test func eachTableKeyIsOneUndoStep() {
    let n = Note("| a | b |\n|---|---|\n| 1 | 2‸ |")
    var states: [String] = []
    func step(_ body: () -> Void) { states.append(n.tv.string); body() }
    step { for c in "xy" { n.type(String(c)) } }
    step { n.press(tab) }          // a new row
    step { n.type("c") }
    n.press(tab)                   // only moves
    step { n.type("d") }
    step { n.press(enter) }        // another row
    step { n.press(enter) }        // and out of the table, without it
    #expect(n.shown == "| a | b |\n|---|---|\n| 1 | 2xy |\n| c | d |\n\n‸")
    step { n.type("after") }
    let end = n.tv.string
    for state in states.reversed() {
        n.undo.undo(); n.turn()
        #expect(n.tv.string == state)
    }
    #expect(!n.undo.canUndo)
    while n.undo.canRedo { n.undo.redo(); n.turn() }
    #expect(n.tv.string == end)
}

/// AppKit closes the undo group of a change made between two events, as by sync, only after the second one.
@MainActor @Test func aChangeFromElsewhereIsNotUndoneWithTheKey() {
    let n = Note("| a | b |\n|---|---|\n| 1 | 2‸ |"), top = NSRange(location: 0, length: 0)
    #expect(n.tv.shouldChangeText(in: top, replacementString: "agent\n\n"))
    n.tv.textStorage!.replaceCharacters(in: top, with: "agent\n\n")
    n.tv.didChangeText()
    let there = n.tv.string
    n.press(enter)
    #expect(n.shown == "agent\n\n| a | b |\n|---|---|\n| 1 | 2 |\n|  | ‸ |")
    n.undo.undo(); n.turn()
    #expect(n.tv.string == there)
    n.undo.undo(); n.turn()
    #expect(n.tv.string == "| a | b |\n|---|---|\n| 1 | 2 |" && !n.undo.canUndo)
}

/// VoiceOver's press, sync, an agent, a picture: they come between two events, not in one.
@MainActor @Test func whatIsTypedAfterAChangeBetweenTwoEventsIsAStepOfItsOwn() {
    let changes: [(Note) -> Void] = [
        { n in _ = runTable(.rowBelow, in: n.tv) },
        { n in undoStep(in: n.tv) { applyCommand(TextCommand(NSRange(), "sync\n\n", n.tv.selectedRange()), in: n.tv) } },
    ]
    for change in changes {
        let n = Note("| a | b |\n|---|---|\n| 1 | 2‸ |")
        var seen: [String] = []
        func see() { seen.append(n.tv.string) }
        func type(_ s: String) -> (Bool, () -> Void) { (true, { n.tv.insertText(s, replacementRange: NSRange(location: NSNotFound, length: 0)) }) }
        AppLoop([type("x"), (true, see), (false, { change(n) }), (false, see), type("w"), type("o"), (true, see),
                  (true, { n.undo.undo() }), (true, see), (true, { n.undo.undo() }), (true, see), (true, { n.undo.undo() }), (true, see)])
        #expect(seen.count == 6 && Set(seen).count == 4)
        #expect(seen[3] == seen[1] && seen[4] == seen[0] && seen[5] == "| a | b |\n|---|---|\n| 1 | 2 |" && !n.undo.canUndo)
    }
}

/// Many links change at once: that is one replacement from the first to the last. ⌘Z must not select all of it, as the
/// next letter would replace it.
@MainActor @Test(arguments: [0, 2]) func undoOfAChangeFromElsewhereKeepsTheSelection(_ length: Int) {
    let n = Note("[[Old]] one\nt‸wo\n[[Old]] three")
    func shown() -> String { (n.tv.string as NSString).replacingCharacters(in: n.tv.selectedRange(), with: "‸") }
    let first = n.tv.string
    n.type("?")   // typed before it: a step of its own
    n.tv.setSelectedRange(NSRange(location: n.tv.selectedRange().location, length: length))
    let old = n.tv.string, new = old.replacingOccurrences(of: "Old", with: "A new one"), was = shown()
    undoStep(in: n.tv) { takeChange(singleEdit(from: old, to: new)!, in: n.tv) { n.tv.textStorage!.replaceCharacters(in: $0, with: $1) } }
    n.turn()
    let now = shown()
    #expect(n.tv.string == new && now == was.replacingOccurrences(of: "Old", with: "A new one"))
    for _ in 0..<2 {
        n.undo.undo(); n.turn()
        #expect(n.tv.string == old && shown() == was)
        n.undo.redo(); n.turn()
        #expect(n.tv.string == new && shown() == now)
    }
    n.undo.undo(); n.turn()
    n.type("x")
    #expect(n.tv.string == was.replacingOccurrences(of: "‸", with: "x"))
    for text in [old, first] {
        n.undo.undo(); n.turn()
        #expect(n.tv.string == text)
    }
    #expect(!n.undo.canUndo)
}

/// Tab or ↩ also ends what an input method composes: it puts in its word, then hands the key on.
@MainActor @Test func aWordPutInByTheSameKeyIsAStepOfItsOwn() {
    for key in [tab, enter] {
        let n = Note("| a | b |\n|---|---|\n| 1 | 2‸ |"), none = NSRange(location: NSNotFound, length: 0)
        for letters in ["d", "đ", "đo"] {
            n.tv.setMarkedText(letters, selectedRange: NSRange(location: letters.utf16.count, length: 0), replacementRange: none)
            n.turn()
        }
        n.tv.insertText("đỏ", replacementRange: none)
        n.press(key)
        #expect(n.tv.string == "| a | b |\n|---|---|\n| 1 | 2đỏ |\n|  |  |")
        n.type("x")
        n.undo.undo(); n.turn()
        #expect(n.tv.string == "| a | b |\n|---|---|\n| 1 | 2đỏ |\n|  |  |")
        n.undo.undo(); n.turn()
        #expect(n.tv.string == "| a | b |\n|---|---|\n| 1 | 2đỏ |")
        n.undo.undo(); n.turn()
        #expect(n.tv.string == "| a | b |\n|---|---|\n| 1 | 2 |" && !n.undo.canUndo)
    }
}

@MainActor @Test func noTableKeyIsOursWhileAnInputMethodComposes() {
    let n = Note("| a | b |\n|---|---|\n| 1 | 2‸ |")
    n.tv.setMarkedText("đo", selectedRange: NSRange(location: 2, length: 0), replacementRange: NSRange(location: NSNotFound, length: 0))
    let text = n.tv.string, marked = n.tv.markedRange(), selected = n.tv.selectedRange()
    #expect(marked.length == 2)
    for key in [tab, backtab, enter] { #expect(!tableKey(key, in: n.tv)) }
    for action in TableAction.allCases { #expect(!runTable(action, in: n.tv), "\(action)") }
    #expect(n.tv.string == text && n.tv.markedRange() == marked && n.tv.selectedRange() == selected)
    n.tv.insertText("đỏ", replacementRange: NSRange(location: NSNotFound, length: 0))
    n.press(tab)
    #expect(n.shown == "| a | b |\n|---|---|\n| 1 | 2đỏ |\n| ‸ |  |")
}

@MainActor @Test func outsideATableTheKeysDoWhatTheyDid() {
    for (before, key, after) in [("x‸\n\n\(table)", tab, "x\t‸\n\n\(table)"), ("x‸\n\n\(table)", enter, "x\n‸\n\n\(table)"),
                                 ("x\n\n‸\(table)", enter, "x\n\n\n‸\(table)"), ("\(table)\n‸", enter, "\(table)\n\n‸"),
                                 ("- a | b‸", tab, "- a | b\t‸"), ("```\n| a | b‸ |\n|---|---|\n```", enter, "```\n| a | b\n‸ |\n|---|---|\n```")] {
        let n = Note(before)
        n.press(key)
        #expect(n.shown == after)
    }
    // ⌥↩ is a plain line break, also in a table.
    let n = Note("| a | b‸ |\n|---|---|")
    n.press(#selector(NSResponder.insertNewlineIgnoringFieldEditor(_:)))
    #expect(n.shown == "| a | b\n‸ |\n|---|---|")
}

@MainActor @Test func aTableNobodyMayEditKeepsItsKeys() {
    let n = Note("| a‸ | b |\n|---|---|\n| 1 | 2 |")
    n.tv.isEditable = false
    for key in [tab, backtab, enter] { #expect(!tableKey(key, in: n.tv)) }
    for action in TableAction.allCases { #expect(!runTable(action, in: n.tv), "\(action)") }
    #expect(n.shown == "| a‸ | b |\n|---|---|\n| 1 | 2 |")
}

@MainActor @Test func aTableCommandNeverReplacesTheSelection() {
    let n = Note("| one‸ | b |\n|---|---|\n| 1 | 2 |")
    for key in [tab, enter] {
        n.tv.setSelectedRange(NSRange(location: 2, length: 3))
        n.press(key)
        #expect(n.tv.string.hasPrefix("| one | b |"))
    }
}

@MainActor @Test func aTableCommandShowsTheCaret() {
    let rows = (0..<200).map { "| \($0) | x |" }.joined(separator: "\n")
    let n = Note("| a | b |\n|---|---|\n\(rows)‸")
    let scroll = NSScrollView(frame: NSRect(x: 0, y: 0, width: 400, height: 300))
    n.tv.isVerticallyResizable = true
    n.tv.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: .greatestFiniteMagnitude)
    n.window.contentView = scroll
    scroll.documentView = n.tv
    n.tv.frame = NSRect(x: 0, y: 0, width: 400, height: 300)
    n.tv.sizeToFit()
    #expect(n.tv.visibleRect.minY == 0)
    n.press(tab)
    #expect(n.shown.hasSuffix("\n| ‸ |  |"))
    #expect(n.tv.visibleRect.minY > 1000)
}
#endif
