import AppKit
import SwiftUI
import WaymarkKit

/// The editor the Format menu talks to (one per window).
@Observable @MainActor
final class EditorController {
    weak var textView: MarkdownTextView?

    /// Applies a text command to the note — only when its text has focus, so ⌘B in the title or
    /// search field never edits the body.
    func run(_ make: (String, NSRange) -> TextCommand?) {
        guard let tv = textView, tv.isEditable, tv.window?.firstResponder === tv,
              let c = make(tv.string, tv.selectedRange()) else { return }
        applyCommand(c, in: tv)
    }
}

/// A text command as a normal, undoable edit (it reaches the save queue like typing).
@MainActor
func applyCommand(_ c: TextCommand, in tv: NSTextView) {
    let r = NSRange(location: Int(c.edit.from), length: Int(c.edit.to - c.edit.from))
    if tv.shouldChangeText(in: r, replacementString: c.edit.insert) {
        tv.textStorage?.replaceCharacters(in: r, with: c.edit.insert)
        tv.didChangeText()
        tv.setSelectedRange(c.selection)
    }
}

/// Markdown styled as you type, over TextKit 2. Styling only sets attributes; the text the
/// user types is exactly what's saved.
struct StyledEditor: NSViewRepresentable {
    let noteId: String
    let initialText: String
    let reload: Browser.Reload?
    let agentLines: [Int]
    let fontSize: Double
    let lineWidth: CGFloat?
    let spellcheck: Bool
    let browser: Browser?        // nil: read-only (the help window)
    var controller: EditorController? = nil
    /// For text that isn't a note yet (quick capture): makes it editable and reports each change.
    var onText: ((String) -> Void)? = nil
    var onEscape: (() -> Void)? = nil

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeNSView(context: Context) -> NSScrollView {
        let scroll = NSScrollView()
        scroll.hasVerticalScroller = true
        scroll.drawsBackground = false
        let tv = MarkdownTextView(usingTextLayoutManager: true)
        tv.isVerticallyResizable = true
        tv.isHorizontallyResizable = false
        tv.autoresizingMask = [.width]
        tv.minSize = .zero
        tv.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: .greatestFiniteMagnitude)
        tv.textContainer?.widthTracksTextView = true
        tv.drawsBackground = false
        tv.isRichText = false
        tv.importsGraphics = false
        tv.allowsUndo = true
        tv.usesFindBar = true
        tv.isIncrementalSearchingEnabled = true
        tv.isAutomaticQuoteSubstitutionEnabled = false
        tv.isAutomaticDashSubstitutionEnabled = false
        tv.isAutomaticTextReplacementEnabled = false
        tv.linkTextAttributes = [.cursor: NSCursor.pointingHand]
        tv.isEditable = browser != nil || onText != nil
        tv.onEscape = onEscape
        tv.string = initialText
        tv.delegate = context.coordinator
        tv.textLayoutManager?.delegate = context.coordinator
        if let browser {
            tv.storeImage = { data in try? await browser.addImage(data) }
        }
        scroll.documentView = tv
        controller?.textView = tv
        context.coordinator.attach(tv)
        apply(tv, scroll, context.coordinator)
        context.coordinator.restyleAll()
        return scroll
    }

    func updateNSView(_ scroll: NSScrollView, context: Context) {
        let tv = scroll.documentView as! MarkdownTextView
        let c = context.coordinator
        let old = c.parent
        c.parent = self
        controller?.textView = tv
        apply(tv, scroll, c)
        // A pending reload restyles after it's taken: tints index the new text, not the shown one.
        let reloading = reload?.id == noteId && c.handled != reload
        if (old.agentLines != agentLines || old.fontSize != fontSize) && !reloading { c.restyleAll() }
        if let r = reload, r.id == noteId, c.handled != r {
            c.handled = r
            // Outside the view update: taking the reload changes the browser's state.
            DispatchQueue.main.async { c.take(r) }
        }
    }

    private func apply(_ tv: NSTextView, _ scroll: NSScrollView, _ c: Coordinator) {
        if tv.isContinuousSpellCheckingEnabled != spellcheck { tv.isContinuousSpellCheckingEnabled = spellcheck }
        if !tv.hasMarkedText() { tv.typingAttributes = c.theme.base }
        // Centre a column of at most `lineWidth` points; the margin leaves room for agent dots.
        let side = lineWidth.map { max(28, (scroll.contentSize.width - $0) / 2) } ?? 28
        if tv.textContainerInset.width != side { tv.textContainerInset = NSSize(width: side, height: 8) }
    }

    @MainActor
    final class Coordinator: NSObject, NSTextViewDelegate, NSTextLayoutManagerDelegate {
        var parent: StyledEditor
        var handled: Browser.Reload?
        var theme: Theme { Theme(fontSize: parent.fontSize) }
        private weak var tv: MarkdownTextView?
        private var lastText = ""
        private var pending: NSRange?          // edited range (in the new text) waiting to restyle
        private var scheduled = false
        private var images: [String: NSImage] = [:]
        private var loading: Set<String> = []
        nonisolated(unsafe) private var observers: [NSObjectProtocol] = []

        init(_ p: StyledEditor) { parent = p }

        func attach(_ tv: MarkdownTextView) {
            self.tv = tv
            lastText = tv.string
            // Flush on deactivate and on window close (quit is drained by the app delegate).
            let flush: @Sendable (Notification) -> Void = { [weak self] _ in
                Task { @MainActor in await self?.parent.browser?.flush() }
            }
            observers = [
                NotificationCenter.default.addObserver(forName: NSApplication.didResignActiveNotification, object: nil, queue: .main, using: flush),
                NotificationCenter.default.addObserver(forName: NSWindow.willCloseNotification, object: nil, queue: .main, using: flush),
            ]
        }

        deinit { observers.forEach(NotificationCenter.default.removeObserver) }

        // MARK: Typing

        func textView(_ tv: NSTextView, shouldChangeTextIn r: NSRange, replacementString s: String?) -> Bool {
            let n = NSRange(location: r.location, length: (s.map { $0 as NSString }?.length ?? 0))
            pending = pending.map { NSUnionRange($0, n) } ?? n
            return true
        }

        func textDidChange(_ n: Notification) {
            guard let tv, !tv.hasMarkedText() else { return }
            parent.browser?.type(text: tv.string, in: parent.noteId)
            parent.onText?(tv.string)
            scheduleRestyle()
            // Just typed "[[": offer note titles.
            if let p = wikiPrefix(tv.string, cursor: tv.selectedRange().location), p.length == 0 {
                DispatchQueue.main.async { tv.complete(nil) }
            }
        }

        func textView(_ tv: NSTextView, completions words: [String], forPartialWordRange r: NSRange,
                      indexOfSelectedItem i: UnsafeMutablePointer<Int>?) -> [String] {
            guard wikiPrefix(tv.string, cursor: NSMaxRange(r)) != nil, let lib = parent.browser?.library else { return words }
            let typed = (tv.string as NSString).substring(with: r)
            return lib.noteTitles.filter { typed.isEmpty || $0.localizedCaseInsensitiveContains(typed) }
        }

        func textView(_ tv: NSTextView, doCommandBy sel: Selector) -> Bool {
            let outdent = sel == #selector(NSResponder.insertBacktab(_:))
            guard outdent || sel == #selector(NSResponder.insertTab(_:)) else { return false }
            guard let c = indentList(tv.string, selection: tv.selectedRange(), outdent: outdent) else { return false }
            applyCommand(c, in: tv)
            return true
        }

        func textView(_ tv: NSTextView, clickedOnLink link: Any, at index: Int) -> Bool {
            guard let url = link as? URL else { return false }
            switch url.scheme {
            case "waymark-check":
                if tv.isEditable, let c = toggleCheckbox(tv.string, at: index) { applyCommand(c, in: tv) }
            case "waymark-note":
                let title = url.absoluteString.dropFirst("waymark-note:".count).removingPercentEncoding ?? ""
                Task { if await parent.browser?.openNote(titled: title) != true { NSSound.beep() } }
            default:
                NSWorkspace.shared.open(url)
            }
            return true
        }

        // MARK: Reloads (agents, sync, other windows)

        /// Shows text changed elsewhere as one undoable replacement that keeps the cursor —
        /// unless something was typed since the reload was offered.
        func take(_ r: Browser.Reload) {
            guard let tv, let browser = parent.browser else { return }
            defer { restyleAll() }   // tints follow the note's current lines either way
            guard tv.string == r.from, browser.acceptReload(r) else { browser.declineReload(r); return }
            guard let e = singleEdit(from: r.from, to: r.text) else { return }
            let range = NSRange(location: Int(e.from), length: Int(e.to - e.from))
            if tv.shouldChangeText(in: range, replacementString: e.insert) {
                tv.textStorage?.replaceCharacters(in: range, with: e.insert)
                tv.didChangeText()  // sends the same text back: no edit
            }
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
            guard let tv, let storage = tv.textStorage else { return }
            let text = tv.string, len = (text as NSString).length
            let range = pending.map { restyleRange(old: lastText, new: text, edited: $0) } ?? NSRange(location: 0, length: len)
            pending = nil
            lastText = text
            guard range.length > 0 || len == 0 else { return }
            let t = theme
            storage.beginEditing()
            storage.setAttributes(t.base, range: range)
            for run in markdownRuns(text, in: range) {
                let r = NSIntersectionRange(run.range, range)
                guard r.length > 0 else { continue }
                let font = storage.attribute(.font, at: r.location, effectiveRange: nil) as? NSFont ?? t.body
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
                let width = (tv?.textContainer?.size.width ?? 600) - 10
                let p = (storage.attribute(.paragraphStyle, at: r.location, effectiveRange: nil) as? NSParagraphStyle ?? theme.paragraph)
                    .mutableCopy() as! NSMutableParagraphStyle
                p.paragraphSpacing = Theme.fitted(img.size, width: max(40, width)).height + 8
                storage.addAttribute(.paragraphStyle, value: p, range: text.paragraphRange(for: r))
                return
            }
            storage.addAttribute(.wmImage, value: hash, range: r)
            guard !loading.contains(hash), let lib = parent.browser?.library else { return }
            loading.insert(hash)
            Task { @MainActor in
                if let d = await lib.image(hash), let img = NSImage(data: d) { images[hash] = img; restyleAll() }
                loading.remove(hash)
            }
        }

        nonisolated func textLayoutManager(_ m: NSTextLayoutManager, textLayoutFragmentFor location: any NSTextLocation,
                                           in element: NSTextElement) -> NSTextLayoutFragment {
            MarkdownFragment(textElement: element, range: element.elementRange)
        }
    }
}
