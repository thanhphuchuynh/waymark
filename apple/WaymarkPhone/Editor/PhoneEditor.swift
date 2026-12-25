import SwiftUI
import UIKit
import UniformTypeIdentifiers
import VisionKit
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
        tv.onLayout = { [weak c] in c?.placeCards(); c?.placeImages() }
        handle?.insertImages = { [weak c] in c?.insertImages($0) }
        handle?.insertText = { [weak c] in c?.insert($0, after: $1) ?? false }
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

    static func dismantleUIView(_ tv: UITextView, coordinator: Coordinator) { coordinator.removeCards(); coordinator.removeOverlays() }

    private func apply(_ tv: UITextView, _ c: Coordinator) {
        let check: UITextSpellCheckingType = spellcheck ? .yes : .no
        if tv.spellCheckingType != check { tv.spellCheckingType = check }
        if tv.markedTextRange == nil { tv.typingAttributes = c.theme.base }
        // A locked note: no recording, and no plain copy dragged out.
        let allowed = browser.openNotePreviewAllowed
        (tv.inputAccessoryView as? FormattingBar)?.recordLocked = !allowed
        tv.textDragInteraction?.isEnabled = allowed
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
        private var lengths: [String: TimeInterval] = [:]            // recordings, by hash
        private var cards: [String: (card: AudioCard, view: UIView & UIContentView)] = [:]
        private var overlays: [String: PhoneImageOverlay] = [:]
        private var analyses: [String: ImageAnalysis] = [:]
        private var analysing: Set<String> = []
        private let analyzer = ImageAnalyzer()
        private var width: CGFloat = 0           // the column's width the image spacing was made for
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

        /// A locked note's text isn't handed to Share.
        func textView(_ textView: UITextView, editMenuForTextIn range: NSRange, suggestedActions: [UIMenuElement]) -> UIMenu? {
            guard !parent.browser.openNotePreviewAllowed else { return nil }
            return UIMenu(children: suggestedActions.filter { ($0 as? UIMenu)?.identifier != .share })
        }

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
            case .record:
                // The card goes where the caret is now, moved along by typing above it meanwhile.
                let browser = parent.browser, id = parent.noteId
                guard let meta = browser.openNote?.meta, meta.id == id, !meta.trashed else { return }
                tv.resignFirstResponder()
                guard RecordingModel.canRecord(in: meta) else { browser.library.recorder.error = lockedRecordMessage; return }
                Task { await browser.library.recorder.start(noteId: id, at: NSMaxRange(sel), in: t) }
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

        /// `text` as its own paragraph under recording `hash` (playback's Insert into Note).
        func insert(_ text: String, after hash: String) -> Bool {
            guard let tv, tv.markedTextRange == nil, let at = audioRange(hash, in: tv.text),
                  let c = textInsertion(text, after: at, in: tv.text) else { return false }
            apply(c)
            return true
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
            return other is UITapGestureRecognizer && v.isDescendant(of: tv) && !(v is PhoneImageOverlay)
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
            var recordings: [StyleRun] = []
            for run in markdownRuns(text, in: range) {
                let r = NSIntersectionRange(run.range, range)
                guard r.length > 0 else { continue }
                let font = storage.attribute(.font, at: r.location, effectiveRange: nil) as? UIFont ?? t.body
                storage.addAttributes(t.attributes(run, font: font), range: r)
                if case .image(let hash) = run.style { image(hash, at: run.range, in: storage, text: text as NSString) }
                if case .audio = run.style { recordings.append(run) }
            }
            for line in agentLineRanges(text as NSString) {
                let r = NSIntersectionRange(line, range)
                guard r.length > 0 else { continue }
                storage.addAttribute(.wmAgent, value: true, range: r)   // the fragment draws tint and dot
            }
            // After the images: a card adds to the room its paragraph already has.
            for run in recordings { recording(run, in: storage, text: text as NSString) }
            storage.endEditing()
            tv.setNeedsLayout()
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
            guard !loading.contains(hash) else { return }
            loading.insert(hash)
            let lib = parent.browser.library
            Task { @MainActor in
                if let d = await lib.recording(hash), let length = AudioPlayer.length(of: d) { lengths[hash] = length; restyleAll() }
                loading.remove(hash)
            }
        }

        /// Puts a card view under each recording reference, at the fragment's `cardFrame`.
        // ponytail: lays the text out down to each card on every pass; fine for note-sized text.
        func placeCards() {
            guard let tv, let layout = tv.textLayoutManager, let content = layout.textContentManager else { return }
            let player = parent.browser.library.audio
            var left = cards, stacked: [ObjectIdentifier: Int] = [:], seen: [String: Int] = [:]
            cards = [:]
            tv.textStorage.enumerateAttribute(.wmAudio, in: NSRange(location: 0, length: tv.textStorage.length)) { v, r, _ in
                guard let card = v as? AudioCard, let f = fragment(at: r.location, layout, content), var frame = f.cardFrame else { return }
                let n = stacked[ObjectIdentifier(f), default: 0]
                stacked[ObjectIdentifier(f)] = n + 1
                let origin = CGPoint(x: tv.textContainerInset.left, y: tv.textContainerInset.top)
                frame = frame.offsetBy(dx: f.layoutFragmentFrame.minX + origin.x,
                                       dy: f.layoutFragmentFrame.minY + origin.y + CGFloat(n) * (AudioCard.height + 8))
                seen[card.hash, default: 0] += 1
                let key = "\(card.hash)#\(seen[card.hash]!)"
                let old = left.removeValue(forKey: key)
                let content = RecordingCard(card: card, noteId: parent.noteId, browser: parent.browser, player: player) { [weak tv] in
                    tv?.resignFirstResponder()
                }
                let config = UIHostingConfiguration { content }.margins(.all, 0)
                let view = old?.view ?? config.makeContentView()
                if old != nil, old?.card != card { view.configuration = config }
                if view.superview == nil { tv.addSubview(view) }
                if view.frame != frame { view.frame = frame }
                cards[key] = (card, view)
            }
            remove(left.values.map { $0 })
        }

        private func fragment(at offset: Int, _ layout: NSTextLayoutManager, _ content: NSTextContentManager) -> PhoneFragment? {
            let start = content.documentRange.location
            guard let at = content.location(start, offsetBy: offset), let upTo = NSTextRange(location: start, end: at) else { return nil }
            layout.ensureLayout(for: upTo)
            return layout.textLayoutFragment(for: at) as? PhoneFragment
        }

        // MARK: Live Text

        /// Puts a Live Text view over each drawn image, at the fragment's `imageFrame`.
        func placeImages() {
            guard let tv, tv.markedTextRange == nil, let layout = tv.textLayoutManager,
                  let content = layout.textContentManager else { return }
            // The room under an image depends on the column's width: rotation changes it.
            let w = tv.textContainer.size.width
            if w != width {
                if width != 0, !images.isEmpty { restyleAll() }
                width = w
            }
            var left = overlays, done: Set<ObjectIdentifier> = [], seen: [String: Int] = [:]
            overlays = [:]
            tv.textStorage.enumerateAttribute(.wmImageHash, in: NSRange(location: 0, length: tv.textStorage.length)) { v, r, _ in
                // A paragraph draws only its first image.
                guard let hash = v as? String, let img = images[hash], let f = fragment(at: r.location, layout, content),
                      var frame = f.imageFrame, done.insert(ObjectIdentifier(f)).inserted else { return }
                frame = frame.offsetBy(dx: f.layoutFragmentFrame.minX + tv.textContainerInset.left,
                                       dy: f.layoutFragmentFrame.minY + tv.textContainerInset.top)
                seen[hash, default: 0] += 1
                let key = "\(hash)#\(seen[hash]!)"
                let view = left.removeValue(forKey: key) ?? PhoneImageOverlay(imageHash: hash, image: img) { [weak self] in
                    self?.parent.browser.panel = .image(hash)
                } copyAll: { [weak self] in
                    self?.copyText(of: hash)
                }
                if view.superview == nil { tv.addSubview(view) }
                view.locked = !parent.browser.openNotePreviewAllowed
                if view.frame != frame { view.frame = frame }
                view.analysis = analyses[hash]
                if analyses[hash] == nil { analyse(hash) }
                overlays[key] = view
            }
            left.values.forEach { $0.removeFromSuperview() }
        }

        private func copyText(of hash: String) {
            let browser = parent.browser
            let model = ImageViewerModel(library: browser.library, noteId: parent.noteId, hash: hash)
            Task { @MainActor in
                await model.load()
                if !model.copyText.isEmpty { copyToPasteboard(model.copyText, locked: !browser.openNotePreviewAllowed) }
                else { UINotificationFeedbackGenerator().notificationOccurred(.error) }
            }
        }

        /// On this iPhone; once per image while the editor lives.
        private func analyse(_ hash: String) {
            guard ImageAnalyzer.isSupported, let image = images[hash], analysing.insert(hash).inserted else { return }
            Task { @MainActor in
                // A failure stays in `analysing`: no retry on every layout.
                guard let a = try? await analyzer.analyze(image, configuration: .init(.text)) else { return }
                analyses[hash] = a
                for o in overlays.values where o.imageHash == hash { o.analysis = a }
            }
        }

        func removeOverlays() {
            overlays.values.forEach { $0.removeFromSuperview() }
            overlays = [:]
        }

        /// Takes card views away; a recording with no card left stops.
        private func remove(_ gone: [(card: AudioCard, view: UIView & UIContentView)]) {
            for g in gone {
                g.view.removeFromSuperview()
                let player = parent.browser.library.audio
                if player.current == g.card.hash,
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
            PhoneFragment(textElement: element, range: element.elementRange)
        }
    }
}

/// Hands photos picked in the note's More menu to its editor.
@MainActor
final class EditorHandle {
    var insertImages: ([Data]) -> Void = { _ in }
    /// Text under a recording's card; false if it couldn't go in.
    var insertText: (String, String) -> Bool = { _, _ in false }
}

/// The editor's text view: ⌘ shortcuts as on the Mac, and pasted images become vault images.
final class EditorTextView: UITextView {
    var perform: (EditorAction) -> Void = { _ in }
    var pasteImages: ([Data]) -> Void = { _ in }
    private var visibleHeight: CGFloat = 0
    var onLayout: () -> Void = {}

    /// TextKit leaves out `paragraphSpacing` after a last line with no newline, and with it the
    /// room for that line's image or card: the bottom inset takes it.
    private func fitBottom() {
        var room: CGFloat = 0
        if textStorage.length > 0, !textStorage.string.hasSuffix("\n") {
            room = (textStorage.attribute(.paragraphStyle, at: textStorage.length - 1, effectiveRange: nil) as? NSParagraphStyle)?.paragraphSpacing ?? 0
        }
        if textContainerInset.bottom != 24 + room { textContainerInset.bottom = 24 + room }
    }

    /// A taller keyboard bar (link suggestions) shrinks the view: keep the line being typed above it.
    override func layoutSubviews() {
        super.layoutSubviews()
        fitBottom()
        onLayout()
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
        pasteImages(data.map { jpegIfNeeded($0) ?? $0 })   // a HEIC photo: the vault takes JPEG
    }
}
