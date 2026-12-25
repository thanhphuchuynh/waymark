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
    /// Before the text is laid out, so that it never shows with an old width or appearance.
    var onLook: (() -> Void)?
    /// The text got the focus, or a click ended: the selection counts, also if it is the same. Shows at once.
    var onSelect: (() -> Void)?
    /// Where a click on a closed table, diagram or formula puts the caret. Nil: there is none at the point.
    var closedCaret: ((NSPoint) -> Int?)?
    /// The Table menu, while the caret is in a table.
    var tableMenu: (() -> NSMenuItem?)?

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
            // Under where the last line is. The usage bounds can stay too tall after lines further up closed.
            let last = layout.textContentManager?.location(layout.documentRange.endLocation, offsetBy: -1)
            if let last { layout.ensureLayout(for: NSTextRange(location: last)) }
            let bottom = last.flatMap(layout.textLayoutFragment(for:))?.layoutFragmentFrame.maxY ?? layout.usageBoundsForTextContainer.maxY
            let top = textContainerOrigin.y + bottom + room + footerGap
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

    /// Takes the keyboard once it is in a window, and shows the cursor.
    var takesFocus = false

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        guard takesFocus, window != nil else { return }
        takesFocus = false
        // After the list has had the click, and the text its width.
        DispatchQueue.main.async { [weak self] in
            guard let self, let window else { return }
            window.makeFirstResponder(self)
            scrollRangeToVisible(selectedRange())
        }
    }

    /// The text column's width, nil for the whole window.
    var lineWidth: CGFloat? { didSet { if lineWidth != oldValue { needsLayout = true } } }

    /// Centres the column; the margin leaves room for agent dots. On layout, as a note that just
    /// opened has no width yet.
    private func fitSides() {
        let side = lineWidth.map { max(28, (bounds.width - $0) / 2) } ?? 28
        if textContainerInset.width != side {
            holdPlace()
            textContainerInset.width = side
        }
    }

    override func layout() {
        fitSides()
        onLook?()
        super.layout()
        fitBottom()
        onLayout?()
        restorePlace()
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsLayout = true
    }

    // MARK: Keeping the place

    /// A line that stays where it is in the window while lines above it get another height.
    private var place: (line: Int, y: CGFloat)?

    /// Call it before lines change their height: the next layout scrolls so that one line keeps its
    /// place. That is the line at `offset`, else the caret's while the text has the focus, else the first in sight.
    func holdPlace(at offset: Int? = nil) {
        guard place == nil, window != nil else { return }
        needsLayout = true
        let seen = visibleRect, focused = window?.firstResponder === self
        for at in [offset, focused ? selectedRange().location : nil, focused ? NSMaxRange(selectedRange()) : nil].compactMap({ $0 }) {
            guard let y = top(of: at), seen.minY <= y, y < seen.maxY else { continue }
            place = (at, y - seen.minY)
            return
        }
        if let first = paragraph(at: seen.minY), let y = top(of: first) { place = (first, y - seen.minY) }
    }

    /// The start of the paragraph at a height of the view.
    private func paragraph(at y: CGFloat) -> Int? {
        guard let layout = textLayoutManager, let content = layout.textContentManager,
              let f = layout.textLayoutFragment(for: CGPoint(x: 0, y: max(0, y - textContainerOrigin.y))) else { return nil }
        return content.offset(from: content.documentRange.location, to: f.rangeInElement.location)
    }

    private func restorePlace() {
        guard let (line, y) = place else { return }
        place = nil
        // Scrolling lays other lines out, which can move this one again.
        for _ in 0..<3 {
            guard let now = top(of: line), abs(now - y - visibleRect.minY) >= 0.5 else { return }
            if now - y + visibleRect.height > frame.height { sizeToFit() }   // it hasn't grown yet
            scroll(NSPoint(x: visibleRect.minX, y: now - y))
            textLayoutManager?.textViewportLayoutController.layoutViewport()
        }
    }

    /// The top of the line at `offset`, in the view.
    private func top(of offset: Int) -> CGFloat? {
        guard let layout = textLayoutManager, let content = layout.textContentManager,
              let at = content.location(content.documentRange.location, offsetBy: offset) else { return nil }
        layout.ensureLayout(for: NSTextRange(location: at))
        // The empty last line is in the paragraph before it.
        guard let f = layout.textLayoutFragment(for: at) ?? content.location(at, offsetBy: -1).flatMap(layout.textLayoutFragment(for:)) else { return nil }
        let i = offset - content.offset(from: content.documentRange.location, to: f.rangeInElement.location)
        let line = f.textLineFragments.last { $0.characterRange.location <= i }
        return f.layoutFragmentFrame.minY + (line?.typographicBounds.minY ?? 0) + textContainerOrigin.y
    }

    // MARK: The selection

    /// The mouse button is down: lines keep their height under the pointer until it is up.
    private(set) var isSelecting = false

    override func mouseDown(with event: NSEvent) {
        let plain = event.clickCount == 1 && event.modifierFlags.isDisjoint(with: [.shift, .control, .option, .command])
        let point = convert(event.locationInWindow, from: nil)
        isSelecting = true
        super.mouseDown(with: event)   // until the button is up
        isSelecting = false
        if plain, selectedRange().length == 0, let caret = closedCaret?(point) {
            setSelectedRange(NSRange(location: caret, length: 0))
            holdPlace(at: paragraph(at: point.y))   // what was clicked stays under the pointer
        }
        onSelect?()
    }

    /// A right-click or a Control-click on a closed block puts the caret where a click would. By itself the
    /// text view picks a word there, of text nobody sees. A click in the selection leaves that as it is.
    override func menu(for event: NSEvent) -> NSMenu? {
        let point = convert(event.locationInWindow, from: nil), caret = closedCaret?(point)
        let inSelection = caret.map { NSLocationInRange($0, selectedRange()) } == true
        let menu = super.menu(for: event)
        if let caret, !inSelection {
            setSelectedRange(NSRange(location: caret, length: 0))
            holdPlace(at: paragraph(at: point.y))
            onSelect?()
        }
        // Not in the delegate's `textView(_:menu:for:at:)`, which comes before the caret is there.
        if let menu, let table = tableMenu?() {
            menu.insertItem(table, at: 0)
            menu.insertItem(.separator(), at: 1)
        }
        return menu
    }

    override func becomeFirstResponder() -> Bool {
        guard super.becomeFirstResponder() else { return false }
        // Next turn: a click that gives the focus goes on to `mouseDown`, and moves the caret first.
        DispatchQueue.main.async { [weak self] in self?.onSelect?() }
        return true
    }

    /// Styling waits for an input method, and layout catches up with it.
    override func unmarkText() {
        super.unmarkText()
        needsLayout = true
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
        if size.width != frame.width { holdPlace() }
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
