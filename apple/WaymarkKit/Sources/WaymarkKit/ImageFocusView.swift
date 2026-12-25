#if os(macOS)
import AppKit

/// A picture inside a text view that can take focus. While it has it, keys and edit commands
/// act on the picture only: nothing reaches the text view, whose caret the user can't see.
open class ImageFocusView: NSView, NSMenuItemValidation {
    /// Where the image's reference ends in the text: the caret goes there when focus goes back.
    /// nil: the selection stays as it is.
    public var referenceEnd: Int? = 0
    open var selectedImageText: String { "" }
    /// Space.
    open func previewImage() {}

    open override var acceptsFirstResponder: Bool { true }

    open override func keyDown(with event: NSEvent) {
        switch event.keyCode {
        case 49: previewImage()
        case 53, 123...126: returnToText()   // Esc, arrows
        default: NSSound.beep()
        }
    }

    private func returnToText() {
        guard let text = superview as? NSTextView, window?.makeFirstResponder(text) == true else { return }
        guard let referenceEnd else { return }
        let caret = NSRange(location: min(referenceEnd, (text.string as NSString).length), length: 0)
        text.setSelectedRange(caret)
        text.scrollRangeToVisible(caret)
    }

    // The Edit menu would otherwise walk up to the text view.

    @objc public func copy(_ sender: Any?) {
        guard !selectedImageText.isEmpty else { NSSound.beep(); return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(selectedImageText, forType: .string)
    }

    @objc public func cut(_ sender: Any?) { NSSound.beep() }
    @objc public func paste(_ sender: Any?) { NSSound.beep() }
    @objc public func pasteAsPlainText(_ sender: Any?) { NSSound.beep() }
    @objc public func delete(_ sender: Any?) { NSSound.beep() }

    public func validateMenuItem(_ item: NSMenuItem) -> Bool {
        switch item.action {
        case #selector(copy(_:)): !selectedImageText.isEmpty
        case #selector(cut(_:)), #selector(paste(_:)), #selector(pasteAsPlainText(_:)), #selector(delete(_:)): false
        default: true
        }
    }
}
#endif
