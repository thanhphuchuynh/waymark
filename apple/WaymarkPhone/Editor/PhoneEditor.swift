import SwiftUI
import UIKit
import UniformTypeIdentifiers
import WaymarkKit

/// The Mac `StyledEditor` in UIKit: Markdown styled as you type, over TextKit 2. Styling only
/// sets attributes; the text the user types is exactly what's saved. Seeded once from the open
/// note; outside changes arrive as `browser.pendingReload`, taken only if nothing was typed since.
struct PhoneEditor: UIViewRepresentable {
    let browser: Browser
    let noteId: String
    /// Called with the id of a note a tapped `[[wiki link]]` opened.
    var onOpenNote: (String) -> Void = { _ in }
    /// Lets the note's More menu insert photos at the cursor.
    var handle: EditorHandle? = nil
    @AppStorage("editorFontSize") private var fontSize = 17.0
    @AppStorage("spellcheck") private var spellcheck = true

    // Read here, in the view's body, so a new reload or agent edit updates the editor.
    private var reload: Browser.Reload? { browser.pendingReload }
    private var agentLines: [Int] { browser.agentReview?.lines ?? [] }

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIView(context: Context) -> UITextView {
        let tv = EditorTextView(usingTextLayoutManager: true)
        tv.accessibilityIdentifier = "body"
        tv.backgroundColor = .clear
        tv.alwaysBounceVertical = true
        tv.keyboardDismissMode = .interactive
        tv.smartQuotesType = .no
        tv.smartDashesType = .no
        tv.smartInsertDeleteType = .no
        tv.isFindInteractionEnabled = true
        tv.linkTextAttributes = [:]   // the theme colours links; checkboxes stay clear under their box
        // Room on the left for the agent margin dot.
        tv.textContainerInset = UIEdgeInsets(top: 8, left: 20, bottom: 24, right: 16)
        // The newest typed text, not the saved body: a rebuild while a save is queued keeps every keystroke.
        tv.text = browser.latestText(for: noteId) ?? ""
        tv.delegate = context.coordinator
        tv.textLayoutManager?.delegate = context.coordinator
        let tap = UITapGestureRecognizer(target: context.coordinator, action: #selector(Coordinator.tapped))
        tap.delegate = context.coordinator
        tv.addGestureRecognizer(tap)
        let c = context.coordinator
        let bar = FormattingBar()
        bar.onAction = { [weak c] in c?.perform($0) }
        bar.suggestions.onPick = { [weak c] in c?.complete($0) }
        tv.inputAccessoryView = bar
        tv.perform = { [weak c] in c?.perform($0) }
        tv.pasteImages = { [weak c] in c?.insertImages($0) }
        handle?.insertImages = { [weak c] in c?.insertImages($0) }
        c.attach(tv, bar: bar)
        apply(tv, c)
        c.restyleAll()
        return tv
    }

    func updateUIView(_ tv: UITextView, context: Context) {
        let c = context.coordinator
        let old = c.parent
        c.parent = self
        apply(tv, c)
        // A pending reload restyles after it's taken: tints index the new text, not the shown one.
        let reloading = reload?.id == noteId && c.handled != reload
        if (old.agentLines != agentLines || old.fontSize != fontSize) && !reloading { c.restyleAll() }
        if let r = reload, r.id == noteId, c.handled != r {
            c.handled = r
            // Outside the view update: taking the reload changes the browser's state.
            DispatchQueue.main.async { c.take(r) }
        }
    }

    private func apply(_ tv: UITextView, _ c: Coordinator) {
        let check: UITextSpellCheckingType = spellcheck ? .yes : .no
        if tv.spellCheckingType != check { tv.spellCheckingType = check }
        if tv.markedTextRange == nil { tv.typingAttributes = c.theme.base }
    }

    @MainActor
    final class Coordinator: NSObject, UITextViewDelegate, NSTextLayoutManagerDelegate, UIGestureRecognizerDelegate {
        var parent: PhoneEditor
        var handled: Browser.Reload?
        var theme: PhoneTheme { PhoneTheme(fontSize: parent.fontSize) }
        private weak var tv: UITextView?
        private weak var bar: FormattingBar?
        private var lastText = ""
        private var lastSent: String?           // the text last handed to the browser
        private var pending: NSRange?          // edited range (in the new text) waiting to restyle
        private var scheduled = false
        private var images: [String: UIImage] = [:]
        private var loading: Set<String> = []
        nonisolated(unsafe) private var observers: [NSObjectProtocol] = []

        init(_ p: PhoneEditor) { parent = p }

        func attach(_ tv: UITextView, bar: FormattingBar) {
            self.tv = tv
            self.bar = bar
            lastText = tv.text
            lastSent = tv.text
            let flush: @Sendable (Notification) -> Void = { [weak self] _ in
                Task { @MainActor in
                    // A word still being composed is committed and queued before the flush.
                    self?.tv?.unmarkText()
                    self?.changed()
                    await self?.parent.browser.flush()
                }
            }
            observers = [NotificationCenter.default.addObserver(forName: UIApplication.willResignActiveNotification,
                                                                object: nil, queue: .main, using: flush)]
        }

        deinit { observers.forEach(NotificationCenter.default.removeObserver) }

        // MARK: Typing

        func textView(_ tv: UITextView, shouldChangeTextIn r: NSRange, replacementText s: String) -> Bool {
            note(r, (s as NSString).length)
            return true
        }

        private func note(_ r: NSRange, _ inserted: Int) {
            let n = NSRange(location: r.location, length: inserted)
            pending = pending.map { NSUnionRange($0, n) } ?? n
        }

        func textViewDidChange(_ tv: UITextView) { changed() }

        /// Queues the text if it changed since it was last sent. Also runs on selection changes:
        /// committing marked text (IME) can leave the text as it was, with no change callback.
        private func changed() {
            guard let tv, tv.markedTextRange == nil, tv.text != lastSent else { return }
            lastSent = tv.text
            parent.browser.type(text: tv.text, in: parent.noteId)
            scheduleRestyle()
        }

        /// A word committed as the keyboard goes away is saved too.
        func textViewDidEndEditing(_ tv: UITextView) { changed() }

        func textViewDidChangeSelection(_ tv: UITextView) {
            guard tv.markedTextRange == nil else { return }
            changed()
            suggest()
            // New typing starts plain: the restyle gives it its Markdown look.
            tv.typingAttributes = theme.base
        }

        /// A text command as a normal, undoable edit that reaches the save queue like typing,
        /// leaving the selection the command gives.
        private func apply(_ c: TextCommand) {
            guard let tv else { return }
            replace(c.edit, selection: c.selection, in: tv)
        }

        private func replace(_ e: TextEdit, selection: NSRange?, in tv: UITextView) {
            let r = NSRange(location: Int(e.from), length: Int(e.to - e.from))
            guard let start = tv.position(from: tv.beginningOfDocument, offset: r.location),
                  let end = tv.position(from: start, offset: r.length),
                  let range = tv.textRange(from: start, to: end) else { return }
            note(r, (e.insert as NSString).length)
            tv.replace(range, withText: e.insert)
            if let selection { tv.selectedRange = selection }
            changed()   // nothing to send if the text view already reported it
        }

        // MARK: Formatting bar and shortcuts

        func perform(_ a: EditorAction) {
            guard let tv else { return }
            // Commands work on committed text; send it even if the command then changes nothing.
            if tv.markedTextRange != nil { tv.unmarkText(); changed() }
            let t = tv.text ?? "", sel = tv.selectedRange
            switch a {
            case .heading(let n): apply(setHeading(t, selection: sel, level: n))
            case .bold: apply(wrap(t, selection: sel, marker: "**"))
            case .italic: apply(wrap(t, selection: sel, marker: "_"))
            case .code: apply(wrap(t, selection: sel, marker: "`"))
            case .link: apply(makeLink(t, selection: sel))
            case .list: apply(toggleList(t, selection: sel))
            case .checkbox: apply(toggleTask(t, selection: sel))
            case .indent, .outdent: if let c = indentList(t, selection: sel, outdent: a == .outdent) { apply(c) }
            case .wikiLink:
                // "[[" before the selection, caret after it: the selection becomes the title typed so far.
                replace(TextEdit(from: UInt32(sel.location), to: UInt32(sel.location), insert: "[["),
                        selection: NSRange(location: NSMaxRange(sel) + 2, length: 0), in: tv)
            case .hideKeyboard: tv.resignFirstResponder()
            case .find: tv.findInteraction?.presentFindNavigator(showingReplace: false)
            case .newNote:
                let browser = parent.browser, open = parent.onOpenNote
                Task {
                    await browser.createNote()
                    if let id = browser.selectedNoteId { open(id) }
                }
            }
        }

        /// Titles for the `[[` being typed at the caret, above the formatting bar.
        private func suggest() {
            guard let tv, let bar else { return }
            let sel = tv.selectedRange
            guard sel.length == 0, let r = wikiPrefix(tv.text, cursor: sel.location) else { bar.suggest([]); return }
            bar.suggest(linkSuggestions(parent.browser.library.noteTitles, typed: (tv.text as NSString).substring(with: r)))
        }

        /// A picked title replaces what was typed after `[[` and closes the link.
        func complete(_ title: String) {
            guard let tv else { return }
            // A composing keyboard (Telex, IME): commit first, then find the prefix in the committed text.
            if tv.markedTextRange != nil { tv.unmarkText(); changed() }
            guard let r = wikiPrefix(tv.text, cursor: tv.selectedRange.location) else { return }
            let s = tv.text as NSString
            let closed = NSMaxRange(r) + 2 <= s.length && s.substring(with: NSRange(location: NSMaxRange(r), length: 2)) == "]]"
            let insert = closed ? title : title + "]]"
            replace(TextEdit(from: UInt32(r.location), to: UInt32(NSMaxRange(r)), insert: insert),
                    selection: NSRange(location: r.location + (title as NSString).length + 2, length: 0), in: tv)
        }

        /// Stores images in the vault and puts their references on their own lines at the caret.
        func insertImages(_ data: [Data]) {
            let browser = parent.browser
            Task { @MainActor [weak self] in
                var refs: [String] = []
                for d in data { if let r = try? await browser.addImage(d) { refs.append(r) } }
                guard let self, let tv = self.tv, !refs.isEmpty else {
                    if !data.isEmpty { UINotificationFeedbackGenerator().notificationOccurred(.error) }
                    return
                }
                if tv.markedTextRange != nil { tv.unmarkText() }
                let s = tv.text as NSString, at = min(tv.selectedRange.location, s.length)
                let lead = at > 0 && s.character(at: at - 1) != 10 ? "\n" : ""
                let text = lead + refs.joined(separator: "\n") + "\n"
                self.replace(TextEdit(from: UInt32(at), to: UInt32(at), insert: text),
                             selection: NSRange(location: at + (text as NSString).length, length: 0), in: tv)
            }
        }

        // MARK: Links (wiki links, task boxes, URLs)

        private func link(at p: CGPoint) -> (URL, Int)? {
            guard let tv, let pos = tv.closestPosition(to: p) else { return nil }
            let i = tv.offset(from: tv.beginningOfDocument, to: pos), len = tv.textStorage.length
            for at in [i, i - 1] where at >= 0 && at < len {
                guard let url = tv.textStorage.attribute(.link, at: at, effectiveRange: nil) as? URL,
                      let s = tv.position(from: tv.beginningOfDocument, offset: at),
                      let e = tv.position(from: s, offset: 1), let r = tv.textRange(from: s, to: e),
                      tv.firstRect(for: r).insetBy(dx: -6, dy: -6).contains(p) else { continue }
                return (url, at)
            }
            return nil
        }

        func gestureRecognizerShouldBegin(_ g: UIGestureRecognizer) -> Bool { link(at: g.location(in: tv)) != nil }

        func gestureRecognizer(_ g: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool { true }

        /// A tap on a link is only ours: the text view's own taps would move the caret.
        func gestureRecognizer(_ g: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer) -> Bool {
            guard let tv, let v = other.view else { return false }
            return other is UITapGestureRecognizer && v.isDescendant(of: tv)
        }

        @objc func tapped(_ g: UITapGestureRecognizer) {
            guard let tv, let (url, index) = link(at: g.location(in: tv)) else { return }
            open(url, at: index)
        }

        /// The tap recognizer opens links (editable text views don't); never the stock handler,
        /// which would hand `waymark-note:` to the system.
        func textView(_ tv: UITextView, primaryActionFor item: UITextItem, defaultAction: UIAction) -> UIAction? { nil }

        private func open(_ url: URL, at index: Int) {
            guard let tv else { return }
            switch url.scheme {
            case "waymark-check":
                // The caret and keyboard stay put; mid-composition offsets aren't the text's.
                guard tv.markedTextRange == nil, let c = toggleCheckbox(tv.text, at: index) else { return }
                replace(c.edit, selection: tv.selectedRange, in: tv)
            case "waymark-note":
                let title = url.absoluteString.dropFirst("waymark-note:".count).removingPercentEncoding ?? ""
                let browser = parent.browser, done = parent.onOpenNote
                Task {
                    if await browser.openNote(titled: title), let id = browser.selectedNoteId { done(id) }
                    else { UINotificationFeedbackGenerator().notificationOccurred(.error) }
                }
            default:
                UIApplication.shared.open(url)
            }
        }

        // MARK: Reloads (sync, agents)

        /// Shows text changed elsewhere as one undoable replacement that keeps the cursor —
        /// unless something was typed since the reload was offered: then it's offered again after the next save.
        func take(_ r: Browser.Reload) {
            guard let tv else { return }
            let browser = parent.browser
            defer { restyleAll() }   // tints follow the note's current lines either way
            guard tv.text == r.from, browser.acceptReload(r) else { browser.declineReload(r); return }
            guard let e = singleEdit(from: r.from, to: r.text) else { return }
            replace(e, selection: nil, in: tv)   // sends the same text back: no edit
        }

        // MARK: Styling

        private func scheduleRestyle() {
            guard !scheduled else { return }
            scheduled = true
            DispatchQueue.main.async { [weak self] in self?.restyle() }
        }

        func restyleAll() {
            pending = nil
            lastText = ""   // forces the whole text
            scheduleRestyle()
        }

        private func restyle() {
            scheduled = false
            guard let tv, tv.markedTextRange == nil else { return }
            let storage = tv.textStorage
            let text = tv.text ?? "", len = (text as NSString).length
            let range = pending.map { restyleRange(old: lastText, new: text, edited: $0) } ?? NSRange(location: 0, length: len)
            pending = nil
            lastText = text
            guard range.length > 0 else { return }
            let t = theme
            storage.beginEditing()
            storage.setAttributes(t.base, range: range)
            for run in markdownRuns(text, in: range) {
                let r = NSIntersectionRange(run.range, range)
                guard r.length > 0 else { continue }
                let font = storage.attribute(.font, at: r.location, effectiveRange: nil) as? UIFont ?? t.body
                storage.addAttributes(t.attributes(run, font: font), range: r)
                if case .image(let hash) = run.style { image(hash, at: run.range, in: storage, text: text as NSString) }
            }
            for line in agentLineRanges(text as NSString) {
                let r = NSIntersectionRange(line, range)
                guard r.length > 0 else { continue }
                storage.addAttribute(.wmAgent, value: true, range: r)   // the fragment draws tint and dot
            }
            storage.endEditing()
        }

        private func agentLineRanges(_ s: NSString) -> [NSRange] {
            let wanted = Set(parent.agentLines)
            guard !wanted.isEmpty else { return [] }
            var out: [NSRange] = [], i = 0
            s.enumerateSubstrings(in: NSRange(location: 0, length: s.length), options: [.byLines, .substringNotRequired]) { _, r, _, _ in
                if wanted.contains(i) { out.append(r) }
                i += 1
            }
            return out
        }

        /// Marks an image reference for the fragment, reserving room under it once it's loaded.
        private func image(_ hash: String, at r: NSRange, in storage: NSTextStorage, text: NSString) {
            if let img = images[hash] {
                storage.addAttribute(.wmImage, value: img, range: r)
                let width = (tv?.textContainer.size.width ?? 360) - 10
                let p = (storage.attribute(.paragraphStyle, at: r.location, effectiveRange: nil) as? NSParagraphStyle ?? theme.paragraph)
                    .mutableCopy() as! NSMutableParagraphStyle
                p.paragraphSpacing = fittedImageSize(img.size, width: max(40, width)).height + 8
                storage.addAttribute(.paragraphStyle, value: p, range: text.paragraphRange(for: r))
                return
            }
            storage.addAttribute(.wmImage, value: hash, range: r)
            guard !loading.contains(hash) else { return }
            loading.insert(hash)
            let lib = parent.browser.library
            Task { @MainActor in
                if let d = await lib.image(hash), let img = UIImage(data: d) { images[hash] = img; restyleAll() }
                loading.remove(hash)
            }
        }

        nonisolated func textLayoutManager(_ m: NSTextLayoutManager, textLayoutFragmentFor location: any NSTextLocation,
                                           in element: NSTextElement) -> NSTextLayoutFragment {
            PhoneFragment(textElement: element, range: element.elementRange)
        }
    }
}

/// Hands photos picked in the note's More menu to its editor.
@MainActor
final class EditorHandle {
    var insertImages: ([Data]) -> Void = { _ in }
}

/// The editor's text view: ⌘ shortcuts as on the Mac, and pasted images become vault images.
final class EditorTextView: UITextView {
    var perform: (EditorAction) -> Void = { _ in }
    var pasteImages: ([Data]) -> Void = { _ in }
    private var visibleHeight: CGFloat = 0

    /// A taller keyboard bar (link suggestions) shrinks the view: keep the line being typed above it.
    override func layoutSubviews() {
        super.layoutSubviews()
        let h = bounds.height - adjustedContentInset.bottom
        defer { visibleHeight = h }
        guard h < visibleHeight, isFirstResponder else { return }
        DispatchQueue.main.async { [self] in
            guard let end = selectedTextRange?.end else { return }
            // The margin takes in the line's descenders, which reach past the caret.
            scrollRectToVisible(caretRect(for: end).insetBy(dx: 0, dy: -8), animated: false)
        }
    }

    private static let keys: [(String, String, EditorAction)] = [
        ("b", "Bold", .bold), ("i", "Italic", .italic), ("k", "Link", .link),
        ("1", "Heading 1", .heading(1)), ("2", "Heading 2", .heading(2)), ("3", "Heading 3", .heading(3)),
        ("n", "New Note", .newNote), ("f", "Find", .find),
    ]

    override var keyCommands: [UIKeyCommand]? {
        Self.keys.enumerated().map { i, k in
            let c = UIKeyCommand(title: k.1, action: #selector(key), input: k.0, modifierFlags: .command, propertyList: i)
            c.wantsPriorityOverSystemBehavior = true
            return c
        }
    }

    @objc private func key(_ c: UIKeyCommand) {
        if let i = c.propertyList as? Int { perform(Self.keys[i].2) }
    }

    override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
        if action == #selector(paste(_:)), isEditable, UIPasteboard.general.hasImages { return true }
        return super.canPerformAction(action, withSender: sender)
    }

    /// Text wins, as on the Mac: only a pasteboard of images alone inserts images.
    override func paste(_ sender: Any?) {
        let pb = UIPasteboard.general
        guard pb.hasImages, !pb.hasStrings else { super.paste(sender); return }
        let data = pb.items.compactMap { item -> Data? in
            for (type, v) in item where UTType(type)?.conforms(to: .image) == true {
                if let d = v as? Data { return d }
                if let img = v as? UIImage { return img.pngData() }
            }
            return nil
        }
        pasteImages(data)
    }
}
