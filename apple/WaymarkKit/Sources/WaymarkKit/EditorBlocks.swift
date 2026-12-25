import CoreGraphics
import Foundation
#if canImport(AppKit)
import AppKit
#else
import UIKit
#endif

extension NSAttributedString.Key {
    /// What a line, or a formula in one, draws over or under its text. `drawBlock` reads it.
    public static let wmBlock = NSAttributedString.Key("wmBlock")
    /// The apps' mark on a line an agent wrote.
    fileprivate static let agent = NSAttributedString.Key("wmAgent")
}

/// How blocks look in one editor. After a change, restyle the whole note.
public struct BlockLook {
    public var body: PlatformFont, mono: PlatformFont
    /// The text's width: the container's without its padding on both sides.
    public var width: CGFloat
    public var dark: Bool
    public var scrollsWideTables: Bool     // iPhone
    public var hint: String?               // Mac: the line under an open table
    /// The editor's own look of a Markdown run, for the text in a grid and for faded marks.
    public var attributes: @MainActor (StyleRun, PlatformFont) -> [NSAttributedString.Key: Any]

    public init(body: PlatformFont, mono: PlatformFont, width: CGFloat, dark: Bool, scrollsWideTables: Bool, hint: String?,
                attributes: @escaping @MainActor (StyleRun, PlatformFont) -> [NSAttributedString.Key: Any]) {
        (self.body, self.mono, self.width, self.dark) = (body, mono, width, dark)
        (self.scrollsWideTables, self.hint, self.attributes) = (scrollsWideTables, hint, attributes)
    }
}

/// The tables, diagrams and formulas of one editor's text: which are open, what they draw, and the
/// pictures they need. One per editor; it only ever sets attributes.
///
/// `textChanged` and `select` name whole lines, in the text they were given. The editor restyles them
/// as it does an edited paragraph, with `style` last. A line stays named until it was styled, so nothing
/// is lost when the editor can't restyle just then.
@MainActor public final class EditorBlocks {
    public var look: BlockLook {
        didSet { if look.width != oldValue.width || look.body != oldValue.body { layouts = [:] } }
    }
    /// Every block shows its source. Restyle the whole note after a change.
    public var showsAllSource = false
    /// How long after the last change an open diagram is drawn again.
    public var pause: Duration = .milliseconds(600)
    /// Whether the note can still be read. Without it nothing is asked for: a lock takes the pictures
    /// away, and the editor of a locked note is there a moment longer.
    public var isReadable: () -> Bool = { true }

    private struct Shown {
        let block: NoteBlock, source: String
        /// Whether each of its lines is a paragraph for TextKit too, so that it can close.
        let closes: Bool
        /// The source before the last change, until `textChanged` says whose change it was.
        var previous: String?
        /// A table's source from before the person changed it. Nil: they didn't.
        var before: String?
        /// What the picture was before the last change: it stays until the new one is ready.
        var last: Renderer.Outcome?
    }

    private let renderer: Renderer
    private let onChange: ([NSRange]) -> Void
    private var text = "" as NSString
    private var shown: [Shown] = []
    private var fences: [NSRange] = []
    private var selection: NSRange?
    /// Where the lines were styled. Its marks are the truth about what each line draws now.
    private weak var storage: NSTextStorage?
    /// Lines that were in a block and aren't any more.
    private var left: [NSRange] = []
    /// The text a line-up leads to: that change isn't the person's.
    private var linedUp: NSString?

    private var layouts: [String: TableLayout] = [:]
    /// How many tables were measured, for the tests.
    private(set) var measured = 0

    /// Every picture the note shows, so that restyling never asks for one again.
    private var pictures: [Renderer.Key: Renderer.Outcome] = [:]
    /// What to ask the renderer for, in order. One at a time: a closed note leaves nothing in line.
    private var line: [Renderer.Key] = []
    private var asking: Renderer.Key?
    /// Formulas whose picture came but wasn't shown yet.
    private var arrived: Set<Renderer.Key> = []
    /// Open formulas, `$` included, as they were styled.
    private var openFormulas: [NSRange] = []
    /// Runs while an open diagram is being typed in.
    private var timer: Task<Void, Never>?

    /// `onChange`: pictures came, and these lines are to be restyled. An editor that can't do that now
    /// (an input method is composing) leaves it: the next `textChanged` or `select` names them again.
    public init(renderer: Renderer, look: BlockLook, onChange: @escaping ([NSRange]) -> Void) {
        (self.renderer, self.look, self.onChange) = (renderer, look, onChange)
    }

    deinit { timer?.cancel() }

    /// The editor goes: no picture is asked for any more, and nothing of the note stays here.
    public func close() {
        timer?.cancel()
        (timer, storage, selection, linedUp, asking) = (nil, nil, nil, nil, nil)
        (text, shown, fences, left, openFormulas) = ("", [], [], [], [])
        (layouts, pictures, line, arrived) = ([:], [:], [], [])
    }

    var holdsNothing: Bool { text.length == 0 && shown.isEmpty && layouts.isEmpty && pictures.isEmpty && line.isEmpty && asking == nil && timer == nil }

    // MARK: Changes

    /// After every change of the text. `byUser`: false for undo, redo and changes from elsewhere.
    public func textChanged(_ text: String, byUser: Bool) -> [NSRange] {
        read(text as NSString)
        let mine = byUser && linedUp?.isEqual(to: text) != true
        linedUp = nil
        for i in shown.indices {
            if mine, let previous = shown[i].previous { shown[i].before = shown[i].before ?? previous }
            shown[i].previous = nil
            if shown[i].before == shown[i].source { shown[i].before = nil }
        }
        askForBlocks()
        return outdated()
    }

    /// Nil: nothing is open.
    public func select(_ selection: NSRange?, in text: String) -> [NSRange] {
        read(text as NSString)
        self.selection = selection
        askForBlocks()
        return outdated()
    }

    /// Finds the blocks of a new text, and carries over what is known about the old ones.
    private func read(_ new: NSString) {
        // By code units: two spellings of "é" are equal as Strings.
        guard !text.isEqual(new) else { return }
        let delta = new.length - text.length, old = shown, oldText = text
        text = new
        let blocks: [NoteBlock]
        (blocks, fences) = scanBlocks(new as String)
        openFormulas.removeAll { NSMaxRange($0) > new.length }
        let places = Dictionary(uniqueKeysWithValues: old.indices.map { (old[$0].block.range.location, $0) })
        var same: Set<Int> = [], drawAgain = false
        shown = blocks.map { block in
            let source = new.substring(with: block.range)
            // The same block before the change: it started here, or as much further back as the text grew.
            let were = [block.range.location, block.range.location - delta].compactMap { places[$0] }.filter { old[$0].block.kind.isLike(block.kind) }
            var now = Shown(block: block, source: source, closes: closes(block.range))
            if let i = were.first(where: { old[$0].source == source }) {
                same.insert(i)
                (now.previous, now.before, now.last) = (old[i].previous, old[i].before, old[i].last)
            } else if key(block) != nil {
                drawAgain = true
                now.last = were.first.flatMap { i in key(old[i].block).flatMap { pictures[$0] } ?? old[i].last }
            } else if let i = were.first {
                (now.previous, now.before) = (old[i].previous ?? old[i].source, old[i].before)
            } else if delta < block.range.length, ![0, delta].contains(where: { oldText.has(source, at: block.range.location - $0) }) {
                // Typed bit by bit. One that was put in at once, or that a change beside it made a table, isn't.
                now.previous = ""
            }
            return now
        }
        if drawAgain { wait() }
        let sources = Set(shown.map(\.source))
        layouts = layouts.filter { sources.contains($0.key) }
        left = left.map { NSRange(location: $0.location + min(0, delta), length: $0.length + abs(delta)) }
        for i in old.indices where !same.contains(i) {
            let r = old[i].block.range
            left += leftovers(NSRange(location: r.location + min(0, delta), length: r.length + abs(delta)))
        }
    }

    /// Lines that still draw for a block they aren't in.
    private func leftovers(_ near: NSRange) -> [NSRange] {
        guard let storage, storage.length == text.length else { return [] }
        var out: [NSRange] = []
        let near = text.lineRange(for: clamped(near))
        storage.enumerateAttribute(.wmBlock, in: near) { value, r, _ in
            guard let mark = value as? BlockMark, !mark.isFormula, !shown.contains(where: { NSIntersectionRange($0.block.range, r).length > 0 }) else { return }
            out.append(text.lineRange(for: r))
        }
        return out
    }

    private func clamped(_ r: NSRange) -> NSRange {
        let from = min(max(0, r.location), text.length)
        return NSRange(location: from, length: min(max(0, NSMaxRange(r) - from), text.length - from))
    }

    /// Not when a line separator, which TextKit doesn't start a paragraph at, is in it or beside it.
    private func closes(_ r: NSRange) -> Bool {
        let from = max(0, r.location - 1), to = min(text.length, NSMaxRange(r) + 1)
        return text.rangeOfCharacter(from: Self.separators, range: NSRange(location: from, length: to - from)).location == NSNotFound
    }
    private static let separators = CharacterSet(charactersIn: "\u{2028}\u{2029}\u{85}")

    // MARK: What is open

    /// Whether an end of the selection is in `r` or at its edge.
    private func touches(_ r: NSRange) -> Bool {
        guard let selection else { return false }
        return [selection.location, NSMaxRange(selection)].contains { r.location <= $0 && $0 <= NSMaxRange(r) }
    }

    private func isOpen(_ r: NSRange) -> Bool { showsAllSource || touches(r) }

    /// The table the selection starts in.
    public var openTable: Table? {
        guard let at = selection?.location, let i = shown.firstIndex(where: { $0.block.range.location <= at && at <= NSMaxRange($0.block.range) }),
              case .table(let table) = shown[i].block.kind else { return nil }
        return table
    }

    private func lines(_ t: Table) -> [NSRange] { [t.header.line, t.delimiter] + t.body.map(\.line) }

    /// The line of an open table that the caret is in.
    private func currentLine(_ lines: [NSRange]) -> Int? {
        guard let selection, let first = lines.first, let last = lines.last else { return nil }
        let at = [selection.location, NSMaxRange(selection)].first { first.location <= $0 && $0 <= NSMaxRange(last) }
        return at.flatMap { at in lines.lastIndex { $0.location <= at } }
    }

    /// What a block is to look like now.
    private enum State {
        case grid, table, plainTable                     // plain: too large for a grid, so never one
        case picture(Renderer.Drawing)
        case source(below: Renderer.Outcome?)
    }

    private func state(_ i: Int) -> State {
        let s = shown[i], open = isOpen(s.block.range) || !s.closes
        if case .table(let table) = s.block.kind {
            guard TableLayout.fits(table, look) else { return .plainTable }
            return open ? .table : .grid
        }
        let known = known(key(s.block)!)
        if !open, case .drawing(let drawing) = known { return .picture(drawing) }
        let below = known ?? s.last
        if case .drawing = below, case .math = s.block.kind { return .source(below: nil) }
        return .source(below: below)
    }

    /// The lines that don't look as they should: a block opened or closed, a picture came, the caret
    /// went to another row.
    private func outdated() -> [NSRange] {
        guard let storage else { return [] }   // never styled: the first time is the whole note
        guard storage.length == text.length else { return [NSRange(location: 0, length: text.length)] }
        var out = left.map { text.lineRange(for: clamped($0)) }
        func mark(_ at: Int) -> BlockMark.Part? {
            at < storage.length ? (storage.attribute(.wmBlock, at: at, effectiveRange: nil) as? BlockMark)?.part : nil
        }
        for i in shown.indices {
            let s = shown[i], at = s.block.range.location, all = text.lineRange(for: s.block.range)
            switch (state(i), mark(at)) {
            case (.grid, .row(let layout, 0)) where layout === layouts[s.source]: break
            case (.plainTable, .plain): break
            case (.table, .tableLine):
                guard case .table(let table) = s.block.kind else { break }
                let lines = lines(table), current = currentLine(lines)
                for (n, line) in lines.enumerated() {
                    if case .tableLine(let first, let last, let tinted)? = mark(line.location),
                       (first, last, tinted) == (n == 0, n == lines.count - 1, n == current) { continue }
                    out.append(text.lineRange(for: line))
                }
            case (.picture(let wanted), .fence(let p)) where p.drawing.page === wanted.page: break
            case (.picture(let wanted), .equation(let p)) where p.drawing.page === wanted.page: break
            case (.source(let below), let first):
                // A formula's source has a look of its own, a diagram's is the editor's.
                switch (s.block.kind, first) {
                case (.math, .plain), (.mermaid, nil): break
                default: out.append(all); continue
                }
                let last = text.lineRange(for: NSRange(location: NSMaxRange(s.block.range), length: 0))
                switch (below, (storage.attribute(.wmBlock, at: min(last.location, storage.length - 1), effectiveRange: nil) as? BlockMark)?.below) {
                case (nil, nil): break
                case (.failed(let wanted)?, .message(let text, _)?) where wanted == text.string: break
                case (.drawing(let wanted)?, .picture(let p)?) where p.drawing.page === wanted.page: break
                default: out.append(all)
                }
            default: out.append(all)
            }
        }
        out += outdatedFormulas(storage)
        // In order, each line once.
        return out.sorted { ($0.location, -$0.length) < ($1.location, -$1.length) }.reduce(into: []) { ranges, r in
            if r.length > 0, ranges.last.map({ NSMaxRange($0) < NSMaxRange(r) }) ?? true { ranges.append(r) }
        }
    }

    private func outdatedFormulas(_ storage: NSTextStorage) -> [NSRange] {
        var out = openFormulas.filter { !isOpen($0) }
        // One that the selection has come to: its picture is still there.
        for end in selection.map({ [$0.location, NSMaxRange($0)] }) ?? [] {
            for at in [end - 1, end] where at >= 0 && at < storage.length {
                var r = NSRange()
                if let mark = storage.attribute(.wmBlock, at: at, effectiveRange: &r) as? BlockMark, case .formula(_, .some) = mark.part { out.append(r) }
            }
        }
        if !arrived.isEmpty {
            var waiting: Set<Renderer.Key> = []
            storage.enumerateAttribute(.wmBlock, in: NSRange(location: 0, length: storage.length)) { value, r, _ in
                guard let mark = value as? BlockMark, case .formula(let key, _) = mark.part, arrived.contains(key), !isOpen(r) else { return }
                waiting.insert(key)
                out.append(r)
            }
            arrived = waiting
        }
        return out.map { text.paragraphRange(for: clamped($0)) }
    }

    // MARK: Lining up

    /// The command that lines up a table the person changed and has left, once. For the next turn of the
    /// main loop after `select`, as an undo step of its own.
    public func lineUpAfterLeaving(_ text: String, selection: NSRange) -> TextCommand? {
        guard self.text.isEqual(to: text) else { return nil }
        for i in shown.indices where shown[i].before != nil && !touches(shown[i].block.range) {
            shown[i].before = nil
            guard let command = lineUp(text, tableAt: shown[i].block.range.location, keeping: selection) else { continue }
            let range = NSRange(location: Int(command.edit.from), length: Int(command.edit.to - command.edit.from))
            linedUp = self.text.replacingCharacters(in: range, with: command.edit.insert) as NSString
            return command
        }
        return nil
    }

    // MARK: Pictures

    private func key(_ block: NoteBlock) -> Renderer.Key? {
        switch block.kind {
        case .table: nil
        case .mermaid(let source): Renderer.Key(kind: .mermaid, source: source, dark: look.dark)
        case .math(let tex): Renderer.Key(kind: .block, source: tex, dark: look.dark)
        }
    }

    /// What came of a picture, else the one made for the other appearance: it has the same size, and
    /// nothing jumps while the new one is made.
    private func known(_ key: Renderer.Key) -> Renderer.Outcome? {
        if let outcome = pictures[key] { return outcome }
        if let outcome = renderer.cached(key) {
            pictures[key] = outcome
            return outcome
        }
        return pictures[Renderer.Key(kind: key.kind, source: key.source, dark: !key.dark)]
    }

    private func ask(_ key: Renderer.Key, first: Bool = false) {
        guard pictures[key] == nil, asking != key, !line.contains(key) else { return }
        line.insert(key, at: first ? 0 : line.count)
        work()
    }

    /// A block that was left before its new picture was drawn looks as before: no line is restyled for it.
    private func askForBlocks() {
        guard storage != nil else { return }   // the first time, `style` asks for everything from the top
        for s in shown { ask(for: s) }
    }

    private func ask(for s: Shown) {
        // While an open one is typed in, the timer asks.
        if let key = key(s.block), timer == nil || !isOpen(s.block.range) { ask(key) }
    }

    private func work() {
        guard asking == nil, let key = line.first else { return }
        guard isReadable() else { line = []; return }
        line.removeFirst()
        asking = key
        Task { [weak self, renderer] in
            let outcome = await renderer.render(key)
            self?.answered(key, outcome)
        }
    }

    private func answered(_ key: Renderer.Key, _ outcome: Renderer.Outcome?) {
        guard asking == key else { return }   // closed meanwhile
        asking = nil
        // Nil: a note locked. Another one, if this one can be read: then it is asked for again, each time.
        guard let outcome else {
            line.insert(key, at: 0)
            return work()
        }
        pictures[key] = outcome
        if key.kind == .inline { arrived.insert(key) }
        work()
        let ranges = outdated()
        if !ranges.isEmpty { onChange(ranges) }
    }

    /// Draws the open diagram or formula block again once nothing has changed for a while.
    private func wait() {
        timer?.cancel()
        timer = Task { [weak self, pause] in
            try? await Task.sleep(for: pause)
            if !Task.isCancelled { self?.drawOpen() }
        }
    }

    private func drawOpen() {
        timer = nil
        let keys = shown.map { key($0.block) }
        line.removeAll { $0.kind != .inline && !keys.contains($0) }   // typed over while it waited
        for case let (s, key?) in zip(shown, keys) where isOpen(s.block.range) { ask(key, first: true) }
    }

    // MARK: Styling

    /// Sets what the blocks and formulas in `range` draw, after every other run.
    public func style(_ storage: NSTextStorage, in range: NSRange) {
        self.storage = storage
        if !text.isEqual(storage.mutableString) { read(storage.mutableString.copy() as! NSString) }
        let range = text.lineRange(for: clamped(range))
        left.removeAll { range.location <= $0.location && NSMaxRange($0) <= NSMaxRange(range) }
        openFormulas.removeAll { NSIntersectionRange($0, range).length > 0 }
        var from = range.location
        for i in shown.indices {
            let lines = text.lineRange(for: shown[i].block.range)
            guard NSMaxRange(lines) > range.location, lines.location < NSMaxRange(range) else { continue }
            formulas(storage, from: from, to: lines.location)
            style(i, storage, in: range)
            from = NSMaxRange(lines)
        }
        formulas(storage, from: from, to: NSMaxRange(range))
        // ponytail: pictures of formulas edited away stay until the whole note is restyled.
        if range.length == text.length { forgetPictures(storage) }
    }

    private func forgetPictures(_ storage: NSTextStorage) {
        var used = Set(shown.compactMap { key($0.block) })
        storage.enumerateAttribute(.wmBlock, in: NSRange(location: 0, length: storage.length)) { value, _, _ in
            if let mark = value as? BlockMark, case .formula(let key, _) = mark.part { used.insert(key) }
        }
        pictures = pictures.filter { key, _ in
            used.contains(key) || { used.contains($0) && pictures[$0] == nil }(Renderer.Key(kind: key.kind, source: key.source, dark: !key.dark))
        }
    }

    private func style(_ i: Int, _ storage: NSTextStorage, in range: NSRange) {
        let s = shown[i], state = state(i)
        ask(for: s)
        switch (state, s.block.kind) {
        case (.grid, .table(let table)): grid(table, layout(table, s.source), storage)
        case (.table, .table(let table)): source(lines(table), table: true, storage, in: range)
        case (.plainTable, .table(let table)): source(lines(table), table: false, storage, in: range)
        case (.picture(let drawing), let kind): close(s.block.range, kind, drawing, storage)
        case (.source(let below), let kind):
            if case .math = kind { equation(s.block.range, storage) }
            if let below = below.map(self.below) { add(below, under: s.block.range, storage) }
        default: break
        }
    }

    private func layout(_ table: Table, _ source: String) -> TableLayout {
        if let known = layouts[source] { return known }
        let new = TableLayout(table, in: text, look: look)
        measured += 1
        layouts[source] = new
        return new
    }

    /// The grid shown for the table that starts at `offset`, for the tests.
    func layout(at offset: Int) -> TableLayout? { shown.first { $0.block.range.location == offset }.flatMap { layouts[$0.source] } }

    /// Closed tables that are wider than the text, for views that scroll. The lines draw the part that
    /// fits, so such a view needs a background of its own.
    public func wideTables() -> [(range: NSRange, layout: TableLayout)] {
        guard look.scrollsWideTables else { return [] }
        return shown.indices.compactMap { i in
            guard case .grid = state(i), let layout = layouts[shown[i].source], layout.size.width > look.width else { return nil }
            return (shown[i].block.range, layout)
        }
    }

    // MARK: The attributes

    private static let tiny = PlatformFont.systemFont(ofSize: 0.1)

    private func fixed(_ height: CGFloat, spacing: CGFloat = 0) -> NSParagraphStyle {
        let p = NSMutableParagraphStyle()
        (p.minimumLineHeight, p.maximumLineHeight, p.paragraphSpacing) = (height, height, spacing)
        p.lineBreakMode = .byClipping   // one line, however long it is
        return p
    }

    private func isAgents(_ line: NSRange, _ storage: NSTextStorage) -> Bool {
        line.length > 0 && storage.attribute(.agent, at: line.location, effectiveRange: nil) != nil
    }

    /// The line's text can't be seen and takes `height`. Its attributes are new: an image, a link or a chip in it goes.
    private func hide(_ line: NSRange, _ height: CGFloat, spacing: CGFloat = 0, _ part: BlockMark.Part, carets: [Int] = [], agent: Bool, _ storage: NSTextStorage) {
        storage.setAttributes([.font: Self.tiny, .foregroundColor: PlatformColor.clear, .paragraphStyle: fixed(height, spacing: spacing),
                               .wmBlock: BlockMark(part, look, carets: carets)], range: text.lineRange(for: line))
        if agent, line.length > 0 { storage.addAttribute(.agent, value: true, range: line) }
    }

    private static let nothing: CGFloat = 0.01   // the height of a hidden line; 0 would mean no limit

    private func grid(_ table: Table, _ layout: TableLayout, _ storage: NSTextStorage) {
        let hidden = isAgents(table.delimiter, storage)
        for (row, r) in ([table.header] + table.body).enumerated() {
            // A cell the row doesn't have: the end of its line.
            let carets = layout.columns.indices.map { $0 < r.cells.count ? NSMaxRange(r.cells[$0]) - r.line.location : r.line.length }
            hide(r.line, layout.rowHeights[row], .row(layout, row), carets: carets, agent: isAgents(r.line, storage) || row == 0 && hidden, storage)
        }
        hide(table.delimiter, Self.nothing, .hidden, agent: false, storage)
    }

    /// Only the Mac has a frame around a closed diagram. Open or closed, it has the same size.
    private var diagramInset: CGFloat { look.scrollsWideTables ? 0 : BlockMark.inset }

    /// A closed diagram or formula: all of it on the first line.
    private func close(_ range: NSRange, _ kind: NoteBlock.Kind, _ drawing: Renderer.Drawing, _ storage: NSTextStorage) {
        var lines: [NSRange] = []
        text.enumerateSubstrings(in: text.lineRange(for: range), options: [.byLines, .substringNotRequired]) { _, line, _, _ in lines.append(line) }
        let agent = lines.contains { isAgents($0, storage) }, first = text.lineRange(for: lines[0])
        for line in lines.dropFirst() { hide(line, Self.nothing, .hidden, agent: false, storage) }
        if case .math = kind {
            let picture = Picture(drawing, look, scale: look.body.pointSize / 16)
            // `$$` with the formula behind it, or on a line of its own.
            let caret = lines.count > 1 ? first.length : text.range(of: "$$", range: first).location - first.location + 2
            hide(lines[0], picture.size.height + 20, .equation(picture), carets: [caret], agent: agent, storage)
        } else {
            let picture = Picture(drawing, look, inset: diagramInset)
            hide(lines[0], BlockMark.fenceHeight, spacing: picture.size.height + 2 * BlockMark.inset, .fence(picture), carets: [first.length], agent: agent, storage)
        }
    }

    /// An open table: fixed-width, on a box. Only the colours and links of the Markdown runs stay.
    private func source(_ lines: [NSRange], table: Bool, _ storage: NSTextStorage, in range: NSRange) {
        let current = currentLine(lines)
        for (n, line) in lines.enumerated() {
            let all = text.lineRange(for: line)
            guard NSIntersectionRange(all, range).length > 0 || all.length == 0 else { continue }
            let last = n == lines.count - 1, p = plainParagraph(at: all.location, storage)
            var below: BlockMark.Below?
            if table, last {
                p.paragraphSpacing = BlockMark.boxShift(look.mono, p) + 4
                if let hint = look.hint {
                    let words = Self.small(hint, .paleLabel)
                    below = .hint(words, height: words.size().height)
                    p.paragraphSpacing += words.size().height + 10
                }
            }
            let mark = BlockMark(table ? .tableLine(first: n == 0, last: last, current: n == current) : .plain, look, below: below)
            var runs: [(NSRange, [NSAttributedString.Key: Any])] = []
            storage.enumerateAttributes(in: all) { old, r, _ in
                var new: [NSAttributedString.Key: Any] = [.font: look.mono, .paragraphStyle: p, .wmBlock: mark]
                for key in [.foregroundColor, .backgroundColor, .link, .strikethroughStyle, .agent] as [NSAttributedString.Key] { new[key] = old[key] }
                runs.append((r, new))
            }
            for (r, new) in runs { storage.setAttributes(new, range: r) }
        }
    }

    /// The source of a `$$` block. Markdown's runs mean nothing in it.
    private func equation(_ range: NSRange, _ storage: NSTextStorage) {
        let all = text.lineRange(for: range)
        var agents: [NSRange] = []
        storage.enumerateAttribute(.agent, in: all) { value, r, _ in if value != nil { agents.append(r) } }
        storage.setAttributes([.font: look.mono, .foregroundColor: PlatformColor.textLabel, .paragraphStyle: plainParagraph(at: all.location, storage), .wmBlock: BlockMark(.plain, look)], range: all)
        for r in agents { storage.addAttribute(.agent, value: true, range: r) }
        for options in [[], .backwards] as [NSString.CompareOptions] {
            let marks = text.range(of: "$$", options: options, range: range)
            storage.addAttributes(look.attributes(StyleRun(range: marks, style: .mark), look.mono), range: marks)
        }
    }

    /// The editor's own paragraph style, without room for an image or a card.
    private func plainParagraph(at offset: Int, _ storage: NSTextStorage) -> NSMutableParagraphStyle {
        let old = offset < storage.length ? storage.attribute(.paragraphStyle, at: offset, effectiveRange: nil) as? NSParagraphStyle : nil
        let p = (old ?? NSParagraphStyle.default).mutableCopy() as! NSMutableParagraphStyle
        p.paragraphSpacing = 0
        return p
    }

    private static func small(_ s: String, _ color: PlatformColor) -> NSAttributedString {
        NSAttributedString(string: s, attributes: [.font: PlatformFont.systemFont(ofSize: 12), .foregroundColor: color])
    }

    private func below(_ outcome: Renderer.Outcome) -> BlockMark.Below {
        switch outcome {
        case .drawing(let drawing): return .picture(Picture(drawing, look, inset: diagramInset))
        case .failed(let message):
            let words = Self.small(message, .systemRed)
            return .message(words, height: ceil(words.boundingRect(with: CGSize(width: look.width, height: .greatestFiniteMagnitude),
                                                                   options: .usesLineFragmentOrigin, context: nil).height))
        }
    }

    /// Draws `below` under the last line of an open block, which keeps its look.
    private func add(_ below: BlockMark.Below, under range: NSRange, _ storage: NSTextStorage) {
        let last = text.lineRange(for: NSRange(location: NSMaxRange(range), length: 0))
        let p = plainParagraph(at: last.location, storage)
        p.paragraphSpacing = below.height + 2 * BlockMark.gap
        storage.addAttributes([.paragraphStyle: p, .wmBlock: BlockMark(.plain, look, below: below)], range: last)
    }

    // MARK: Formulas in the text

    private func formulas(_ storage: NSTextStorage, from: Int, to: Int) {
        var at = from
        while at < to {
            let hit = text.range(of: "$", options: .literal, range: NSRange(location: at, length: to - at))
            guard hit.location != NSNotFound else { return }
            if let fence = fences.last(where: { $0.location <= hit.location }), hit.location < NSMaxRange(fence) {
                at = NSMaxRange(fence)
                continue
            }
            let line = text.lineRange(for: hit)
            at = NSMaxRange(line)
            formulas(storage, line: line)
        }
    }

    private func formulas(_ storage: NSTextStorage, line: NSRange) {
        var above: CGFloat = 0, below: CGFloat = 0, tall = false
        let paragraph = text.paragraphRange(for: line)
        let style = storage.attribute(.paragraphStyle, at: paragraph.location, effectiveRange: nil) as? NSParagraphStyle ?? .default
        for run in markdownRuns(text.substring(with: line)) {
            guard case .math(let tex) = run.style else { continue }
            // With its two `$`.
            let r = NSRange(location: line.location + run.range.location - 1, length: run.range.length + 2)
            let key = Renderer.Key(kind: .inline, source: tex, dark: look.dark), open = isOpen(r)
            arrived.remove(key)
            if open { openFormulas.append(r) } else { ask(key) }
            let known = known(key)
            if case .failed = known { storage.addAttribute(.foregroundColor, value: PlatformColor.systemRed, range: r) }
            guard !open, case .drawing(let drawing) = known else {
                storage.addAttribute(.wmBlock, value: BlockMark(.formula(key, nil), look), range: r)
                continue
            }
            let font = storage.attribute(.font, at: r.location, effectiveRange: nil) as? PlatformFont ?? look.body
            let picture = Picture(drawing, look, scale: font.pointSize / 16)
            var hidden: [NSAttributedString.Key: Any] = [.font: Self.tiny, .foregroundColor: PlatformColor.clear, .paragraphStyle: style,
                                                         .wmBlock: BlockMark(.formula(key, picture), look, carets: [1])]
            hidden[.agent] = storage.attribute(.agent, at: r.location, effectiveRange: nil)
            storage.setAttributes(hidden, range: r)
            // The first `$` keeps its font, and with it the line its height, and is as wide as the picture.
            // Not the last character: what comes after the space counts as half of it for the caret.
            let mark = NSRange(location: r.location, length: 1)
            storage.addAttribute(.font, value: font, range: mark)
            storage.addAttribute(.kern, value: picture.size.width - storage.attributedSubstring(from: r).size().width, range: mark)

            let ascent = font.ascender, descent = -font.descender
            above = max(above, ascent, picture.baseline)
            below = max(below, descent, picture.size.height - picture.baseline)
            if above + below + 2 > max(1, style.lineHeightMultiple) * (ascent + descent + font.leading) { tall = true }
        }
        guard tall else { return }
        // So tall that neither the line above nor the one below is touched, nor what comes after the paragraph.
        let p = style.mutableCopy() as! NSMutableParagraphStyle
        p.minimumLineHeight = max(p.minimumLineHeight, above + below + 2)
        p.paragraphSpacing += max(0, below + look.body.descender)
        storage.addAttribute(.paragraphStyle, value: p, range: paragraph)
    }

    // MARK: Clicks

    /// Where a click puts the caret, for closed blocks only: the end of the cell's text, or the start of
    /// the code or formula. `point` counts from the fragment's own origin.
    public func caret(at point: CGPoint, in fragment: NSTextLayoutFragment) -> Int? {
        guard let content = fragment.textLayoutManager?.textContentManager else { return nil }
        let start = content.offset(from: content.documentRange.location, to: fragment.rangeInElement.location)
        for (mark, r, frame) in marks(fragment) where !mark.carets.isEmpty {
            // The whole line is the block's, also beside the grid.
            guard mark.isFormula ? frame.contains(point) : frame.minY <= point.y && point.y < frame.maxY else { continue }
            if case .row(let layout, _) = mark.part { return start + mark.carets[layout.column(at: point.x - frame.minX)] }
            return start + r.location + mark.carets[0]
        }
        return nil
    }
}

private extension NSString {
    func has(_ s: String, at offset: Int) -> Bool {
        let r = NSRange(location: offset, length: s.utf16.count)
        return offset >= 0 && NSMaxRange(r) <= length && compare(s, options: .literal, range: r) == .orderedSame
    }
}

private extension NoteBlock.Kind {
    func isLike(_ other: Self) -> Bool {
        switch (self, other) {
        case (.table, .table), (.mermaid, .mermaid), (.math, .math): true
        default: false
        }
    }
}
