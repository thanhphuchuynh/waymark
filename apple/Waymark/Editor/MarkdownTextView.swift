import AppKit
import WaymarkKit

/// The editor's text view: images pasted or dropped become vault images; `[[` completes
/// note titles. Everything else is a stock NSTextView (spell check, Find, Writing Tools…).
final class MarkdownTextView: NSTextView {
    /// Stores image bytes and returns the Markdown that shows them.
    var storeImage: ((Data) async -> String?)?
    /// Esc hands control back (quick capture hides) instead of opening completions.
    var onEscape: (() -> Void)?

    /// Positions the recording cards.
    var onLayout: (() -> Void)?

    /// Shown under the text, but no part of it: Select All, Find and copy don't see it.
    /// As tall as its `intrinsicContentSize`.
    var footer: NSView? {
        didSet {
            oldValue?.removeFromSuperview()
            if let footer { addSubview(footer) }
            needsLayout = true
        }
    }
    /// Between the text and the footer; a click there is on the text.
    private let footerGap: CGFloat = 34
    private var footerRoom: CGFloat = 0

    /// TextKit leaves out `paragraphSpacing` after a last line with no newline, and with it the
    /// room for that line's image or card: the text view adds it below the text, then the footer's.
    private func fitBottom() {
        var room: CGFloat = 0
        if let s = textStorage, s.length > 0, !s.string.hasSuffix("\n") {
            room = (s.attribute(.paragraphStyle, at: s.length - 1, effectiveRange: nil) as? NSParagraphStyle)?.paragraphSpacing ?? 0
        }
        if let footer, let container = textContainer, let layout = textLayoutManager {
            let height = footer.intrinsicContentSize.height, pad = container.lineFragmentPadding
            let top = textContainerOrigin.y + layout.usageBoundsForTextContainer.maxY + room + footerGap
            let frame = NSRect(x: textContainerOrigin.x + pad, y: top, width: max(40, container.size.width - 2 * pad), height: height)
            if footer.frame != frame { footer.frame = frame }
            // A section that shrinks leaves its room while it is on screen: less room would scroll
            // the line being typed.
            footerRoom = max(height == 0 ? 0 : footerGap + height, min(footerRoom, footerGap + visibleRect.maxY - top))
            room += footerRoom
        }
        // The inset is added above and below; the origin keeps the top at 8.
        guard textContainerInset.height != 8 + room / 2 else { return }
        textContainerInset.height = 8 + room / 2
        sizeToFit()   // the inset alone doesn't resize the view
    }

    override var textContainerOrigin: NSPoint { NSPoint(x: super.textContainerOrigin.x, y: 8) }

    /// Takes the keyboard once it is in a window.
    var takesFocus = false
    /// Scrolls to the cursor when it first gets the keyboard: a cursor placed below the fold.
    var showsCaret = false

    override func becomeFirstResponder() -> Bool {
        let taken = super.becomeFirstResponder()
        if taken, showsCaret {
            showsCaret = false
            // After a click has put the cursor where it landed.
            DispatchQueue.main.async { [weak self] in if let self { scrollRangeToVisible(selectedRange()) } }
        }
        return taken
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        guard takesFocus, window != nil else { return }
        takesFocus = false
        // After the list has had the click, and the text its width.
        DispatchQueue.main.async { [weak self] in
            guard let self, let window else { return }
            window.makeFirstResponder(self)
        }
    }

    /// The text column's width, nil for the whole window.
    var lineWidth: CGFloat? { didSet { if lineWidth != oldValue { needsLayout = true } } }

    /// Centres the column; the margin leaves room for agent dots. On layout, as a note that just
    /// opened has no width yet.
    private func fitSides() {
        let side = lineWidth.map { max(28, (bounds.width - $0) / 2) } ?? 28
        if textContainerInset.width != side { textContainerInset.width = side }
    }

    override func layout() {
        fitSides()
        super.layout()
        fitBottom()
        onLayout?()
    }

    /// With the footer's room below the text, a new line at the window's bottom edge would send a
    /// caret in the note's last paragraph to the middle: scroll by the line, as without a footer.
    override func scrollRangeToVisible(_ range: NSRange) {
        guard footerRoom > 0, range.length == 0, let text = textStorage?.string as NSString?, range.location <= text.length,
              NSMaxRange(text.paragraphRange(for: range)) == text.length, let layout = textLayoutManager,
              let at = layout.textContentManager?.location(layout.documentRange.location, offsetBy: range.location) else {
            super.scrollRangeToVisible(range)
            return
        }
        let caret = NSTextRange(location: at)
        layout.ensureLayout(for: caret)
        var line: CGRect?
        layout.enumerateTextSegments(in: caret, type: .standard) { _, frame, _, _ in line = frame; return false }
        guard let line = line?.offsetBy(dx: textContainerOrigin.x, dy: textContainerOrigin.y),
              line.minY < visibleRect.maxY + 2 * line.height, line.maxY > visibleRect.minY else {
            super.scrollRangeToVisible(range)   // from further away the middle is fine
            return
        }
        scrollToVisible(line.insetBy(dx: 0, dy: -8))
    }

    /// The footer moves with every change, also while an input method is composing.
    override func didChangeText() {
        super.didChangeText()
        needsLayout = true
    }

    override func setFrameSize(_ size: NSSize) {
        super.setFrameSize(size)
        needsLayout = true
    }

    override func cancelOperation(_ sender: Any?) {
        if let onEscape { onEscape() } else { super.cancelOperation(sender) }
    }

    // MARK: Images

    private func insertImages(_ data: [Data], at index: Int) {
        guard let storeImage else { return }
        Task { @MainActor in
            var refs: [String] = []
            for d in data { if let r = await storeImage(d) { refs.append(r) } }
            guard !refs.isEmpty else { NSSound.beep(); return }
            let s = string as NSString
            let at = min(index, s.length)
            let lead = at > 0 && s.character(at: at - 1) != 10 ? "\n" : ""
            let text = lead + refs.joined(separator: "\n") + "\n"
            let r = NSRange(location: at, length: 0)
            if shouldChangeText(in: r, replacementString: text) {
                textStorage?.replaceCharacters(in: r, with: text)
                didChangeText()
                setSelectedRange(NSRange(location: at + (text as NSString).length, length: 0))
            }
        }
    }

    override func paste(_ sender: Any?) {
        let data = pastedImages(.general)
        if data.isEmpty { super.paste(sender) } else { insertImages(data, at: selectedRange().location) }
    }

    override func performDragOperation(_ sender: any NSDraggingInfo) -> Bool {
        let data = pastedImages(sender.draggingPasteboard)
        guard !data.isEmpty else { return super.performDragOperation(sender) }
        insertImages(data, at: characterIndexForInsertion(at: convert(sender.draggingLocation, from: nil)))
        return true
    }

    // MARK: [[ completion

    override var rangeForUserCompletion: NSRange {
        wikiPrefix(string, cursor: selectedRange().location) ?? super.rangeForUserCompletion
    }

    override func insertCompletion(_ word: String, forPartialWordRange r: NSRange, movement: Int, isFinal: Bool) {
        let wiki = wikiPrefix(string, cursor: NSMaxRange(r)) != nil
        super.insertCompletion(word, forPartialWordRange: r, movement: movement, isFinal: isFinal)
        guard wiki, isFinal, movement != NSCancelTextMovement else { return }
        let at = selectedRange().location, s = string as NSString
        if at + 2 > s.length || s.substring(with: NSRange(location: at, length: 2)) != "]]" { insertText("]]", replacementRange: selectedRange()) }
        else { setSelectedRange(NSRange(location: at + 2, length: 0)) }
    }
}

/// A text view hides its subviews from VoiceOver: the footer comes after the text instead.
final class EditorScrollView: NSScrollView {
    override func accessibilityChildren() -> [Any]? {
        let footer = (documentView as? MarkdownTextView)?.footer
        return (super.accessibilityChildren() ?? []) + NSAccessibility.unignoredChildren(from: footer.map { [$0] } ?? [])
    }
}
