#if os(macOS)
import AppKit

/// A text command as a normal, undoable edit (it reaches the save queue like typing). An edit of nothing
/// only sets the selection: no change, and no undo step.
@MainActor public func applyCommand(_ c: TextCommand, in tv: NSTextView) {
    if c.edits {
        let r = NSRange(location: Int(c.edit.from), length: Int(c.edit.to - c.edit.from))
        guard tv.shouldChangeText(in: r, replacementString: c.edit.insert) else { return }
        tv.textStorage?.replaceCharacters(in: r, with: c.edit.insert)
        tv.didChangeText()
    }
    tv.setSelectedRange(c.selection)
}

/// Runs a table command at the caret, as an undo step of its own. False: there is nothing to do here.
@MainActor public func runTable(_ action: TableAction, in tv: NSTextView) -> Bool {
    // While an input method composes, nothing moves the caret or rewrites its line.
    guard tv.isEditable, !tv.hasMarkedText(), let c = tableCommand(tv.string, selection: tv.selectedRange(), action) else { return false }
    tv.breakUndoCoalescing()
    // A change made since the last event (sync, an image, a word an input method put in) left its group open.
    if c.edits, let undo = tv.undoManager, undo.groupsByEvent, undo.groupingLevel == 1 {
        undo.endUndoGrouping()
        undo.beginUndoGrouping()
    }
    applyCommand(c, in: tv)
    tv.breakUndoCoalescing()
    tv.scrollRangeToVisible(tv.selectedRange())
    return true
}

private extension TextCommand {
    /// False: it only sets the selection.
    var edits: Bool { edit.from < edit.to || !edit.insert.isEmpty }
}

/// Tab, ⇧Tab and ↩ with the caret in a table. False: the key does what it does elsewhere.
@MainActor public func tableKey(_ key: Selector, in tv: NSTextView) -> Bool {
    switch key {
    case #selector(NSResponder.insertTab(_:)): runTable(.nextCell, in: tv)
    case #selector(NSResponder.insertBacktab(_:)): runTable(.previousCell, in: tv)
    case #selector(NSResponder.insertNewline(_:)): runTable(.newRow, in: tv)
    default: false
    }
}
#endif
