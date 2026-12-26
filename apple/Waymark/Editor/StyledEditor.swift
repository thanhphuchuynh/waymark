import AppKit
import SwiftUI
import VisionKit
import WaymarkKit

/// The editor the Format menu talks to (one per window).
@Observable @MainActor
final class EditorController {
    weak var textView: MarkdownTextView?
    /// The image Quick Look shows (Space on an image).
    var preview: URL?

    /// Starts recording; the card will go where the caret is now.
    func record(in browser: Browser) {
        guard let note = browser.openNote, !note.meta.trashed else { return }
        let id = note.meta.id
        let shown = textView?.string ?? browser.latestText(for: id) ?? note.body
        let caret = textView.map { NSMaxRange($0.selectedRange()) } ?? (shown as NSString).length
        Task { await browser.library.recorder.start(noteId: id, at: caret, in: shown) }
    }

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
    /// Its placeholders show as chips.
    var isTemplate = false

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeNSView(context: Context) -> NSScrollView {
        let scroll = EditorScrollView()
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
        let coordinator = context.coordinator
        tv.onLayout = { [weak coordinator] in coordinator?.placeCards(); coordinator?.placeImages() }
        if let browser {
            tv.storeImage = { data in try? await browser.addImage(data) }
            let openWindow = context.environment.openWindow
            tv.footer = BacklinksFooter(browser: browser) { id, inNewTab in
                if inNewTab { openTab(openWindow, note: id) } else { Task { await browser.show(id) } }
            }
        }
        scroll.documentView = tv
        controller?.textView = tv
        context.coordinator.attach(tv)
        apply(tv, context.coordinator)
        context.coordinator.restyleAll()
        // A note just made from a template: the cursor goes where `{{cursor}}` was.
        if let start = browser?.library.takeCaret(noteId) {
            tv.setSelectedRange(NSRange(location: caretLocation(start.at, in: initialText), length: 0))
            tv.takesFocus = start.focus
            tv.showsCaret = true
        }
        return scroll
    }

    func updateNSView(_ scroll: NSScrollView, context: Context) {
        let tv = scroll.documentView as! MarkdownTextView
        let c = context.coordinator
        let old = c.parent
        c.parent = self
        controller?.textView = tv
        apply(tv, c)
        // A pending reload restyles after it's taken: tints index the new text, not the shown one.
        let reloading = reload?.id == noteId && c.handled != reload
        if (old.agentLines != agentLines || old.fontSize != fontSize || old.isTemplate != isTemplate) && !reloading {
            c.restyleAll()
        }
        if let r = reload, r.id == noteId, c.handled != r {
            c.handled = r
            // Outside the view update: taking the reload changes the browser's state.
            DispatchQueue.main.async { c.take(r) }
        }
    }

    static func dismantleNSView(_ scroll: NSScrollView, coordinator: Coordinator) {
        coordinator.forgetUndo()   // ⌘Z never edits a hidden note, and a locked one's text goes
        coordinator.removeCards()
        coordinator.removeOverlays()
        (scroll.documentView as? MarkdownTextView)?.footer = nil   // another note's lines go with it
    }

    private func apply(_ tv: MarkdownTextView, _ c: Coordinator) {
        if tv.isContinuousSpellCheckingEnabled != spellcheck { tv.isContinuousSpellCheckingEnabled = spellcheck }
        if !tv.hasMarkedText() { tv.typingAttributes = c.theme.base }
        tv.lineWidth = lineWidth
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
        private var width: CGFloat = 0           // the column's width the image spacing was made for
        private var images: [String: NSImage] = [:]
        private var loading: Set<String> = []
        private var lengths: [String: TimeInterval] = [:]            // recordings, by hash
        private var cards: [String: (card: AudioCard, view: RecordingCardView)] = [:]
        private var overlays: [String: ImageOverlay] = [:]
        private var analyses: [String: ImageAnalysis] = [:]
        private var analysing: Set<String> = []
        private let analyzer = ImageAnalyzer()
        nonisolated(unsafe) private var observers: [NSObjectProtocol] = []
        /// The window's undo manager, once this editor has changed something.
        private weak var undo: UndoManager?

        init(_ p: StyledEditor) { parent = p }

        func attach(_ tv: MarkdownTextView) {
            self.tv = tv
            lastText = tv.string
            // Flush on deactivate and on window close (quit is drained by the app delegate).
            let flush: @Sendable (Notification) -> Void = { [weak self] _ in
                Task { @MainActor in await self?.parent.browser?.flush() }
            }
            // TextKit 2 sends no textDidChange for undo or redo: without this they are never saved.
            // Only the window's manager this text is in; an editor out of its window doesn't answer.
            let undone: @Sendable (Notification) -> Void = { [weak self] n in
                let manager = (n.object as AnyObject?).map(ObjectIdentifier.init)
                MainActor.assumeIsolated {
                    guard let self, let tv = self.tv, tv.window != nil, tv.undoManager.map(ObjectIdentifier.init) == manager,
                          tv.string != self.parent.browser?.latestText(for: self.parent.noteId) else { return }
                    self.textDidChange(Notification(name: NSText.didChangeNotification, object: tv))
                }
            }
            observers = [
                NotificationCenter.default.addObserver(forName: .NSUndoManagerDidUndoChange, object: nil, queue: .main, using: undone),
                NotificationCenter.default.addObserver(forName: .NSUndoManagerDidRedoChange, object: nil, queue: .main, using: undone),
                NotificationCenter.default.addObserver(forName: NSApplication.didResignActiveNotification, object: nil, queue: .main, using: flush),
                NotificationCenter.default.addObserver(forName: NSWindow.willCloseNotification, object: nil, queue: .main, using: flush),
            ]
        }

        deinit { observers.forEach(NotificationCenter.default.removeObserver) }

        // MARK: Typing

        /// The window's undo stack would outlive the editor.
        func forgetUndo() { undo?.removeAllActions() }

        func textView(_ tv: NSTextView, shouldChangeTextIn r: NSRange, replacementString s: String?) -> Bool {
            undo = tv.undoManager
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
            let selection = movedSelection(tv.selectedRange(), from: r.from, to: r.text)
            if tv.shouldChangeText(in: range, replacementString: e.insert) {
                tv.textStorage?.replaceCharacters(in: range, with: e.insert)
                tv.didChangeText()  // sends the same text back: no edit
                tv.setSelectedRange(selection)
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
            var recordings: [StyleRun] = []
            for run in markdownRuns(text, in: range) {
                let r = NSIntersectionRange(run.range, range)
                guard r.length > 0 else { continue }
                let font = storage.attribute(.font, at: r.location, effectiveRange: nil) as? NSFont ?? t.body
                storage.addAttributes(t.attributes(run, font: font), range: r)
                if case .image(let hash) = run.style { image(hash, at: run.range, in: storage, text: text as NSString) }
                if case .audio = run.style { recordings.append(run) }
            }
            // After the Markdown runs: a chip keeps its look inside code and headings.
            for run in parent.isTemplate ? placeholderRuns(text, in: range) : [] {
                let font = storage.attribute(.font, at: run.range.location, effectiveRange: nil) as? NSFont ?? t.body
                storage.addAttributes(t.attributes(run, font: font), range: run.range)
            }
            for line in agentLineRanges(text as NSString) {
                let r = NSIntersectionRange(line, range)
                guard r.length > 0 else { continue }
                storage.addAttribute(.wmAgent, value: true, range: r)   // the fragment draws tint and dot
            }
            // After the images: a card adds to the room its paragraph already has.
            for run in recordings { recording(run, in: storage, text: text as NSString) }
            storage.endEditing()
            tv.needsLayout = true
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
                storage.addAttribute(.wmImageHash, value: hash, range: r)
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

        /// Marks a recording reference and, once its length is known, reserves room for its card.
        private func recording(_ run: StyleRun, in storage: NSTextStorage, text: NSString) {
            guard case .audio(let hash, let name) = run.style else { return }
            if let length = lengths[hash] {
                storage.addAttribute(.wmAudio, value: AudioCard(hash: hash, name: name, length: length), range: run.range)
                let p = (storage.attribute(.paragraphStyle, at: run.range.location, effectiveRange: nil) as? NSParagraphStyle ?? theme.paragraph)
                    .mutableCopy() as! NSMutableParagraphStyle
                p.paragraphSpacing += AudioCard.height + 8
                storage.addAttribute(.paragraphStyle, value: p, range: text.paragraphRange(for: run.range))
                return
            }
            storage.addAttribute(.wmAudio, value: hash, range: run.range)
            guard !loading.contains(hash), let lib = parent.browser?.library else { return }
            loading.insert(hash)
            Task { @MainActor in
                if let d = await lib.recording(hash), let length = AudioPlayer.length(of: d) { lengths[hash] = length; restyleAll() }
                loading.remove(hash)
            }
        }

        /// Puts a card view under each recording reference, at the fragment's `cardFrame`.
        // ponytail: lays the text out down to each card on every pass; fine for note-sized text.
        func placeCards() {
            guard let tv, let player = parent.browser?.library.audio, let storage = tv.textStorage, let layout = tv.textLayoutManager, let content = layout.textContentManager else { return }
            var left = cards, stacked: [ObjectIdentifier: Int] = [:], seen: [String: Int] = [:]
            cards = [:]
            storage.enumerateAttribute(.wmAudio, in: NSRange(location: 0, length: storage.length)) { v, r, _ in
                guard let card = v as? AudioCard, let f = fragment(at: r.location, layout, content), var frame = f.cardFrame else { return }
                let n = stacked[ObjectIdentifier(f), default: 0]
                stacked[ObjectIdentifier(f)] = n + 1
                let origin = tv.textContainerOrigin
                frame = frame.offsetBy(dx: f.layoutFragmentFrame.minX + origin.x,
                                       dy: f.layoutFragmentFrame.minY + origin.y + CGFloat(n) * (AudioCard.height + 8))
                seen[card.hash, default: 0] += 1
                let key = "\(card.hash)#\(seen[card.hash]!)"
                let old = left.removeValue(forKey: key)
                let view = old?.view ?? RecordingCardView()
                view.show(RecordingCard(card: card, noteId: parent.noteId, browser: parent.browser, player: player))
                view.referenceEnd = NSMaxRange(r)
                if view.superview == nil { tv.addSubview(view) }
                if view.frame != frame { view.frame = frame }
                cards[key] = (card, view)
            }
            remove(left.values.map { $0 })
        }

        private func fragment(at offset: Int, _ layout: NSTextLayoutManager, _ content: NSTextContentManager) -> MarkdownFragment? {
            let start = content.documentRange.location
            guard let at = content.location(start, offsetBy: offset), let upTo = NSTextRange(location: start, end: at) else { return nil }
            layout.ensureLayout(for: upTo)
            return layout.textLayoutFragment(for: at) as? MarkdownFragment
        }

        // MARK: Live Text

        /// Puts a Live Text view over each drawn image, at the fragment's `imageFrame`.
        func placeImages() {
            guard let tv, !tv.hasMarkedText(), let browser = parent.browser, let storage = tv.textStorage,
                  let layout = tv.textLayoutManager, let content = layout.textContentManager else { return }
            // The room under an image depends on the column's width: the panel opening changes it.
            if let w = tv.textContainer?.size.width, w != width {
                if width != 0, !images.isEmpty { restyleAll() }
                width = w
            }
            var left = overlays, done: Set<ObjectIdentifier> = [], seen: [String: Int] = [:]
            overlays = [:]
            storage.enumerateAttribute(.wmImageHash, in: NSRange(location: 0, length: storage.length)) { v, r, _ in
                // A paragraph draws only its first image.
                guard let hash = v as? String, let f = fragment(at: r.location, layout, content),
                      var frame = f.imageFrame, done.insert(ObjectIdentifier(f)).inserted else { return }
                let origin = tv.textContainerOrigin
                frame = frame.offsetBy(dx: f.layoutFragmentFrame.minX + origin.x, dy: f.layoutFragmentFrame.minY + origin.y)
                seen[hash, default: 0] += 1
                let key = "\(hash)#\(seen[hash]!)"
                let view = left.removeValue(forKey: key) ?? ImageOverlay(imageHash: hash, browser: browser) { [weak self] url in
                    self?.parent.controller?.preview = url
                }
                if view.superview == nil { tv.addSubview(view) }
                if view.frame != frame { view.frame = frame }
                view.referenceEnd = NSMaxRange(r)
                view.analysis = analyses[hash]
                if analyses[hash] == nil { analyse(hash) }
                overlays[key] = view
            }
            left.values.forEach { $0.removeFromSuperview() }
        }

        /// On this Mac; once per image while the editor lives.
        private func analyse(_ hash: String) {
            guard ImageAnalyzer.isSupported, let image = images[hash], analysing.insert(hash).inserted else { return }
            Task { @MainActor in
                // A failure stays in `analysing`: no retry on every layout.
                guard let a = try? await analyzer.analyze(image, orientation: .up, configuration: .init(.text)) else { return }
                analyses[hash] = a
                for o in overlays.values where o.imageHash == hash { o.analysis = a }
            }
        }

        func removeOverlays() {
            overlays.values.forEach { $0.removeFromSuperview() }
            overlays = [:]
        }

        /// Takes card views away; a recording with no card left stops.
        private func remove(_ gone: [(card: AudioCard, view: RecordingCardView)]) {
            for g in gone {
                g.view.removeFromSuperview()
                if let player = parent.browser?.library.audio, player.current == g.card.hash,
                   !cards.values.contains(where: { $0.card.hash == g.card.hash }) { player.stop() }
            }
        }

        /// The editor is going away.
        func removeCards() {
            let gone = Array(cards.values)
            cards = [:]
            remove(gone)
        }

        nonisolated func textLayoutManager(_ m: NSTextLayoutManager, textLayoutFragmentFor location: any NSTextLocation,
                                           in element: NSTextElement) -> NSTextLayoutFragment {
            MarkdownFragment(textElement: element, range: element.elementRange)
        }
    }
}
