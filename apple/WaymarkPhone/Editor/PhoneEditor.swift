import SwiftUI
import UIKit
import WaymarkKit

/// The Mac `StyledEditor` in UIKit: Markdown styled as you type, over TextKit 2. Styling only
/// sets attributes; the text the user types is exactly what's saved. Seeded once from the open
/// note; outside changes arrive as `browser.pendingReload`, taken only if nothing was typed since.
struct PhoneEditor: UIViewRepresentable {
    let browser: Browser
    let noteId: String
    /// Called with the id of a note a tapped `[[wiki link]]` opened.
    var onOpenNote: (String) -> Void = { _ in }
    @AppStorage("editorFontSize") private var fontSize = 17.0
    @AppStorage("spellcheck") private var spellcheck = true

    // Read here, in the view's body, so a new reload or agent edit updates the editor.
    private var reload: Browser.Reload? { browser.pendingReload }
    private var agentLines: [Int] { browser.agentReview?.lines ?? [] }

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIView(context: Context) -> UITextView {
        let tv = UITextView(usingTextLayoutManager: true)
        tv.accessibilityIdentifier = "body"
        tv.backgroundColor = .clear
        tv.alwaysBounceVertical = true
        tv.keyboardDismissMode = .interactive
        tv.smartQuotesType = .no
        tv.smartDashesType = .no
        tv.smartInsertDeleteType = .no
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
        c.attach(tv)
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
        private var lastText = ""
        private var lastSent: String?           // the text last handed to the browser
        private var pending: NSRange?          // edited range (in the new text) waiting to restyle
        private var scheduled = false
        private var images: [String: UIImage] = [:]
        private var loading: Set<String> = []
        nonisolated(unsafe) private var observers: [NSObjectProtocol] = []

        init(_ p: PhoneEditor) { parent = p }

        func attach(_ tv: UITextView) {
            self.tv = tv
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

        func textViewDidChangeSelection(_ tv: UITextView) {
            guard tv.markedTextRange == nil else { return }
            changed()
            // New typing starts plain: the restyle gives it its Markdown look.
            tv.typingAttributes = theme.base
        }

        /// A text command as a normal, undoable edit that reaches the save queue like typing.
        private func apply(_ e: TextEdit, selection: NSRange?, in tv: UITextView) {
            let r = NSRange(location: Int(e.from), length: Int(e.to - e.from))
            guard let start = tv.position(from: tv.beginningOfDocument, offset: r.location),
                  let end = tv.position(from: start, offset: r.length),
                  let range = tv.textRange(from: start, to: end) else { return }
            note(r, (e.insert as NSString).length)
            tv.replace(range, withText: e.insert)
            if let selection { tv.selectedRange = selection }
            changed()   // nothing to send if the text view already reported it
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
                if let c = toggleCheckbox(tv.text, at: index) { apply(c.edit, selection: c.selection, in: tv) }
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
            apply(e, selection: nil, in: tv)   // sends the same text back: no edit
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
