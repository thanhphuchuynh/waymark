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

    /// TextKit leaves out `paragraphSpacing` after a last line with no newline, and with it the
    /// room for that line's image or card: the text view adds it below the text.
    private func fitBottom() {
        var room: CGFloat = 0
        if let s = textStorage, s.length > 0, !s.string.hasSuffix("\n") {
            room = (s.attribute(.paragraphStyle, at: s.length - 1, effectiveRange: nil) as? NSParagraphStyle)?.paragraphSpacing ?? 0
        }
        // The inset is added above and below; the origin keeps the top at 8.
        guard textContainerInset.height != 8 + room / 2 else { return }
        textContainerInset.height = 8 + room / 2
        sizeToFit()   // the inset alone doesn't resize the view
    }

    override var textContainerOrigin: NSPoint { NSPoint(x: super.textContainerOrigin.x, y: 8) }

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
