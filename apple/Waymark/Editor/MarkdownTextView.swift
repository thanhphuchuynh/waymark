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
    /// The mouse button was pressed in the text, and is up again.
    var onPressed: (() -> Void)?
    /// Where a click on a closed table, diagram or formula puts the caret. Nil: there is none at the point.
    var closedCaret: ((NSPoint) -> Int?)?
    /// Where something dropped at an offset goes if a closed block is there: behind it. Nil: there is none.
    var dropPlace: ((Int) -> Int?)?
    /// The Table menu, while the caret is in a table.
    var tableMenu: ((_ click: Int) -> NSMenuItem?)?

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

    /// Takes the keyboard once it is in a window.
    var takesFocus = false
    /// Scrolls to the cursor when it first gets the keyboard: a cursor placed below the fold.
    var showsCaret = false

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

    private var place: LinePlace?

    /// Call it before lines change their height: the next layout scrolls so that one line keeps its place.
    func holdPlace(at offset: Int? = nil) {
        guard place == nil, window != nil else { return }
        needsLayout = true
        place = LinePlace(in: self, at: offset)
    }

    /// The text at `old` in `text` became `new` while the place is held.
    func placeMoved(_ old: NSRange, to new: String, in text: String) { place?.moved(old, to: new, in: text) }

    private func restorePlace() {
        place?.restore(in: self)
        if !inLiveResize { place = nil }
    }

    /// The same line through all of it: at each step anew, the lines would creep away.
    override func viewWillStartLiveResize() {
        super.viewWillStartLiveResize()
        holdPlace()
    }

    override func viewDidEndLiveResize() {
        super.viewDidEndLiveResize()
        needsLayout = true   // which lets go of it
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
        onPressed?()
        if plain, selectedRange().length == 0, let caret = closedCaret?(point) { open(caret, clicked: point) } else { onSelect?() }
    }

    /// The caret goes into a closed block. The line that was clicked stays under the pointer, as far as the
    /// caret's is in the window then.
    private func open(_ caret: Int, clicked point: NSPoint) {
        setSelectedRange(NSRange(location: caret, length: 0))
        holdPlace(at: line(at: point.y)?.location)
        onSelect?()
        layoutSubtreeIfNeeded()
        if let line = lineFrame(at: caret) { scrollToVisible(line) }   // no further than that: AppKit would go to the middle
    }

    /// A right-click or a Control-click on a closed block puts the caret where a click would. By itself the
    /// text view picks a word there, of text nobody sees. A click in the selection leaves that as it is.
    override func menu(for event: NSEvent) -> NSMenu? {
        let point = convert(event.locationInWindow, from: nil), caret = closedCaret?(point)
        let click = caret ?? characterIndexForInsertion(at: point)
        let inSelection = caret.map { NSLocationInRange($0, selectedRange()) } == true
        let menu = super.menu(for: event)
        if let caret, !inSelection { open(caret, clicked: point) }
        // Not in the delegate's `textView(_:menu:for:at:)`, which comes before the caret is there.
        if let menu, let table = tableMenu?(click) {
            menu.insertItem(table, at: 0)
            menu.insertItem(.separator(), at: 1)
        }
        return menu
    }

    override func becomeFirstResponder() -> Bool {
        guard super.becomeFirstResponder() else { return false }
        // Next turn: a click that gives the focus goes on to `mouseDown`, and moves the caret first.
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            onSelect?()
            guard showsCaret else { return }
            showsCaret = false
            layoutSubtreeIfNeeded()   // a table that opens there holds the place, and would scroll back
            scrollRangeToVisible(selectedRange())
        }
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
              NSMaxRange(text.paragraphRange(for: range)) == text.length, let line = lineFrame(at: range.location),
              line.minY < visibleRect.maxY + 2 * line.height, line.maxY > visibleRect.minY else {
            super.scrollRangeToVisible(range)   // from further away the middle is fine
            return
        }
        scrollToVisible(line.insetBy(dx: 0, dy: -8))
    }

    /// Where a caret at `offset` stands: as high as its line.
    private func lineFrame(at offset: Int) -> CGRect? {
        guard let layout = textLayoutManager, let at = layout.textContentManager?.location(layout.documentRange.location, offsetBy: offset) else { return nil }
        let caret = NSTextRange(location: at)
        layout.ensureLayout(for: caret)
        var line: CGRect?
        layout.enumerateTextSegments(in: caret, type: .standard) { _, frame, _, _ in line = frame; return false }
        return line?.offsetBy(dx: textContainerOrigin.x, dy: textContainerOrigin.y)
    }

    /// The caret's line, if it is in the window. Not laid out for this when it isn't: that would move what is.
    var caretInSight: CGRect? {
        let at = selectedRange().location, seen = visibleRect
        guard window?.firstResponder === self, let first = line(at: seen.minY + 1), let last = line(at: seen.maxY - 1),
              first.location <= at, at <= NSMaxRange(last), let line = lineFrame(at: at), seen.intersects(line) else { return nil }
        return line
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
            let behind = dropPlace?(min(index, s.length)), at = behind ?? min(index, s.length)
            let lead = at > 0 && s.character(at: at - 1) != 10 ? "\n" : "", lines = refs.joined(separator: "\n")
            let text = behind == nil ? lead + lines + "\n" : EditorBlocks.gap + lines
            let r = NSRange(location: at, length: 0)
            undoStep(in: self) {
                guard shouldChangeText(in: r, replacementString: text) else { return }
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
        let data = pastedImages(sender.draggingPasteboard), at = convert(sender.draggingLocation, from: nil)
        guard data.isEmpty else {
            insertImages(data, at: characterIndexForInsertion(at: at))
            return true
        }
        dropsBehind = dropPlace?(super.characterIndexForInsertion(at: at)) != nil
        defer { dropsBehind = false }
        guard super.performDragOperation(sender) else { return false }
        // AppKit selects all that came in. With the line breaks that is at the block's edge, and would open it.
        let new = selectedRange()
        if dropsBehind, new.length > 2 { setSelectedRange(NSRange(location: new.location + 2, length: new.length - 2)) }
        return true
    }

    /// Text is being dropped on a closed block.
    private var dropsBehind = false

    /// Drags ask this, also for the mark that shows where the text will go.
    override func characterIndexForInsertion(at point: NSPoint) -> Int {
        let i = super.characterIndexForInsertion(at: point)
        return dropPlace?(i) ?? i
    }

    /// AppKit puts dropped text in with this, at the selection.
    override func readSelection(from board: NSPasteboard, type: NSPasteboard.PasteboardType) -> Bool {
        let r = selectedRange()
        // As an edit of its own: AppKit keeps track of the words it has to take away at the end of a move.
        if dropsBehind, shouldChangeText(in: r, replacementString: EditorBlocks.gap) {
            textStorage?.replaceCharacters(in: r, with: EditorBlocks.gap)
            didChangeText()
            setSelectedRange(NSRange(location: r.location + 2, length: 0))
        }
        return super.readSelection(from: board, type: type)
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

final class EditorScrollView: NSScrollView {
    /// A bar that comes above the text takes its room from the bottom: the line with the caret, often just clicked, stays in view.
    override func setFrameSize(_ size: NSSize) {
        let tv = documentView as? MarkdownTextView
        let caret = size.height < frame.height && !inLiveResize ? tv?.caretInSight : nil
        super.setFrameSize(size)
        if let caret { tv?.scrollToVisible(caret.insetBy(dx: 0, dy: -8)) }
    }

    /// A text view hides its subviews from VoiceOver: the footer comes after the text instead.
    override func accessibilityChildren() -> [Any]? {
        let footer = (documentView as? MarkdownTextView)?.footer
        return (super.accessibilityChildren() ?? []) + NSAccessibility.unignoredChildren(from: footer.map { [$0] } ?? [])
    }
}
