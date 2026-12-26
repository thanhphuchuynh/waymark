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

/// A change that isn't typing, as an undo step of its own: ⌘Z takes back neither what was typed before with it, nor what
/// is typed next.
@MainActor public func undoStep(in tv: NSTextView, _ change: () -> Void) {
    tv.breakUndoCoalescing()
    // What changed since the last event (sync, an image, a word an input method put in) left its group open.
    if let undo = tv.undoManager, undo.groupsByEvent, undo.groupingLevel == 1 {
        undo.endUndoGrouping()
        undo.beginUndoGrouping()
    }
    change()
    tv.breakUndoCoalescing()
    // Between two events AppKit closes this group only after the next one, which would be undone with it: an empty one goes
    // first. Only in a running app: without its loop a posted event ends the process, and the package's tests with it.
    if NSApp?.isRunning == true, let nothing = NSEvent.otherEvent(with: .applicationDefined, location: .zero, modifierFlags: [], timestamp: 0,
                                                                  windowNumber: 0, context: nil, subtype: 0, data1: 0, data2: 0) {
        NSApp.postEvent(nothing, atStart: true)
    }
}

/// A change from elsewhere, put in by `replace`: the selection stays by its words, also through ⌘Z and ⇧⌘Z. Many places
/// that change at once are one edit, and AppKit's own undo selects all of it, for the next letter to replace.
@MainActor public func takeChange(_ e: TextEdit, in tv: NSTextView, replace: @escaping (NSRange, String) -> Void) {
    let old = tv.string, range = NSRange(location: Int(e.from), length: Int(e.to - e.from))
    let back = TextEdit(from: e.from, to: e.from + UInt32(e.insert.utf16.count), insert: (old as NSString).substring(with: range))
    let undo = tv.undoManager
    undo?.disableUndoRegistration()
    let may = tv.shouldChangeText(in: range, replacementString: e.insert)
    undo?.enableUndoRegistration()
    guard may else { return }
    undo?.registerUndo(withTarget: tv) { tv in MainActor.assumeIsolated { takeChange(back, in: tv, replace: replace) } }
    let selection = movedSelection(tv.selectedRange(), from: old, to: (old as NSString).replacingCharacters(in: range, with: e.insert))
    replace(range, e.insert)
    tv.setSelectedRange(selection)   // first: the table or formula with the caret stays open
    tv.didChangeText()
}

/// Runs a table command at the caret, as an undo step of its own. False: there is nothing to do here.
@MainActor public func runTable(_ action: TableAction, in tv: NSTextView) -> Bool {
    // While an input method composes, nothing moves the caret or rewrites its line.
    guard tv.isEditable, !tv.hasMarkedText(), let c = tableCommand(tv.string, selection: tv.selectedRange(), action) else { return false }
    // Moving is no step: what was undone can still be redone.
    if c.edits { undoStep(in: tv) { applyCommand(c, in: tv) } } else { applyCommand(c, in: tv) }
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
