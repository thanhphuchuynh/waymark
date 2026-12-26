#if os(macOS)
import AppKit

/// What changed in a text since its look was last set. The storage tells it, so undo and redo count too:
/// TextKit 2 tells a text view's delegate nothing of those. Make it the storage's delegate.
@MainActor public final class EditedRange: NSObject, NSTextStorageDelegate {
    private var range: NSRange?
    public var isEmpty: Bool { range == nil }

    /// In the text as it is now, as one range. Nil: nothing.
    public func take() -> NSRange? {
        defer { range = nil }
        return range
    }

    public nonisolated func textStorage(_ storage: NSTextStorage, didProcessEditing mask: NSTextStorageEditActions, range new: NSRange, changeInLength delta: Int) {
        guard mask.contains(.editedCharacters) else { return }
        MainActor.assumeIsolated {
            guard let old = range else { return range = new }
            // What changed before ends as much further on as this put in, unless it is all in front of this.
            let from = min(old.location, new.location), end = NSMaxRange(old)
            range = NSRange(location: from, length: max(NSMaxRange(new), new.location < end ? end + delta : end) - from)
        }
    }
}
#endif
