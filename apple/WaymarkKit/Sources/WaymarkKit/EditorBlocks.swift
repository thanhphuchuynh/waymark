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
/// as it does an edited paragraph, with `style` last. What a line draws is only in its marks: as long as
/// they aren't right it is named again, so nothing is lost when the editor can't restyle just then.
@MainActor public final class EditorBlocks {
    public var look: BlockLook {
        didSet { if look.width != oldValue.width || look.body != oldValue.body { for i in shown.indices { shown[i].layout = nil } } }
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
        /// The grid, once it was measured for this source.
        var layout: TableLayout?
    }

    private let renderer: Renderer
    private let onChange: ([NSRange]) -> Void
    private var text = "" as NSString
    private var shown: [Shown] = []
    private var fences: [NSRange] = []
    private var selection: NSRange?
    /// Where the lines were styled. Its marks are the truth about what each line draws now.
    private weak var storage: NSTextStorage?
    /// The text a line-up leads to: that change isn't the person's.
    private var linedUp: NSString?

    /// How many tables were measured, for the tests.
    private(set) var measured = 0

    /// Every picture the note shows, so that restyling never asks for one again.
    private var pictures: [Renderer.Key: Renderer.Outcome] = [:]
    /// What to ask the renderer for, in order. One at a time: a closed note leaves nothing in line.
    private var line: [Renderer.Key] = []
    private var asking: Renderer.Key?
    /// Runs while an open diagram is being typed in.
    private var timer: Task<Void, Never>?
    private var closed = false

    /// `onChange`: pictures came, and these lines are to be restyled. An editor that can't do that now
    /// (an input method is composing) leaves it: the next `textChanged` or `select` names them again.
    public init(renderer: Renderer, look: BlockLook, onChange: @escaping ([NSRange]) -> Void) {
        (self.renderer, self.look, self.onChange) = (renderer, look, onChange)
    }

    deinit { timer?.cancel() }

    /// The editor goes: no picture is asked for any more, and nothing of the note stays here or comes back.
    public func close() {
        closed = true
        timer?.cancel()
        (timer, storage, selection, linedUp, asking) = (nil, nil, nil, nil, nil)
        (text, shown, fences) = ("", [], [])
        (pictures, line) = ([:], [])
    }

    var holdsNothing: Bool { text.length == 0 && shown.isEmpty && pictures.isEmpty && line.isEmpty && asking == nil && timer == nil }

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
        return outdated()
    }

    /// Nil: nothing is open.
    public func select(_ selection: NSRange?, in text: String) -> [NSRange] {
        read(text as NSString)
        self.selection = closed ? nil : selection
        return outdated()
    }

    /// Finds the blocks of a new text, and carries over what is known about the old ones.
    private func read(_ new: NSString) {
        // By code units: two spellings of "é" are equal as Strings.
        guard !closed, case let new = flat(new), !text.isEqual(new) else { return }   // a copy: it can be the text storage, which goes on changing
        let delta = new.length - text.length, old = shown, oldText = text
        text = new
        let blocks: [NoteBlock]
        (blocks, fences) = scanBlocks(text as String)
        let places = Dictionary(uniqueKeysWithValues: old.indices.map { (old[$0].block.range.location, $0) })
        /// What was in the same place: it started here, or as much further back as the text grew.
        func before(_ block: NoteBlock) -> [Int] {
            [block.range.location, block.range.location - delta].compactMap { places[$0] }.filter { old[$0].block.kind.isLike(block.kind) }
        }
        // Native strings: a piece of a text view's text is slow to compare.
        let sources = blocks.map { block in
            var source = text.substring(with: block.range)
            source.makeContiguousUTF8()
            return source
        }
        var was = zip(blocks, sources).map { block, source in before(block).first { old[$0].source == source } }
        // Many edits at once move a block by a part of that. It is still the same one.
        var moved = Dictionary(grouping: Set(old.indices).subtracting(was.compactMap { $0 }).sorted(by: >)) { old[$0].source }
        for i in was.indices where was[i] == nil { was[i] = moved[sources[i]]?.popLast() }
        let stayed = Set(was.compactMap { $0 })
        lazy var oldSources = Set(old.map(\.source))
        lazy var changed = singleEdit(from: oldText as String, to: text as String)
            .map { NSRange(location: Int($0.from), length: $0.insert.utf16.count) } ?? NSRange()
        /// Whether it has the old table's header line, and no other table that changed or is new has it.
        func isOnlyOne(_ table: Table, like old: NoteBlock) -> Bool {
            guard case .table(let old) = old.kind else { return false }
            let header = text.substring(with: table.header.line)
            guard header == oldText.substring(with: old.header.line) else { return false }
            return blocks.indices.filter { i in
                if was[i] == nil, case .table(let t) = blocks[i].kind { text.substring(with: t.header.line) == header } else { false }
            }.count == 1
        }
        var drawAgain = false
        shown = blocks.indices.map { i in
            let block = blocks[i]
            var now = Shown(block: block, source: sources[i], closes: closes(block.range))
            if let i = was[i] {
                (now.previous, now.before, now.last, now.layout) = (old[i].previous, old[i].before, old[i].last, old[i].layout)
                return now
            }
            // One that is still there, only elsewhere, isn't what this was: this one is new.
            let places = before(block)
            var place = places.first { !stayed.contains($0) }
            // Links that changed above and in it moved it by a part of that.
            if places.isEmpty, case .table(let table) = block.kind {
                let header = text.substring(with: table.header.line)
                let all = old.indices.filter { i in
                    if !stayed.contains(i), case .table(let t) = old[i].block.kind { oldText.substring(with: t.header.line) == header } else { false }
                }
                if all.count == 1, isOnlyOne(table, like: old[all[0]].block) { place = all[0] }   // it goes through all blocks: once
            }
            if key(block) != nil {
                drawAgain = true
                now.last = place.flatMap { i in key(old[i].block).flatMap { pictures[$0] } ?? old[i].last }
            } else if case .table(let table) = block.kind, place != nil || places.isEmpty {
                let was = place.map { old[$0] }, isTyped = isTyped(changed, in: table, block.range, was: was?.block, oldText)
                // What was typed before still counts after a change beyond this table (Enter out of it is one), if this is
                // surely the same: sync can put another where it was. Not known again until the next edit in it: one whose
                // delimiter row was broken for a key, that lost a column by hand, was pasted elsewhere, or became its twin.
                if let was, was.before != nil, !isAllSelected(was.block), isTyped || isOnlyOne(table, like: was.block) { now.before = was.before }
                // A copy of another table isn't typing.
                if isTyped, !oldSources.contains(sources[i]) { now.previous = was.map { $0.previous ?? $0.source } ?? "" }
            }
            return now
        }
        if drawAgain { wait() }
    }

    /// Whether the change of a table, or the change that made it one, can be the person's typing. A table that
    /// was put in, or is between other edits, is left alone.
    private func isTyped(_ changed: NSRange, in table: Table, _ range: NSRange, was old: NoteBlock?, _ oldText: NSString) -> Bool {
        // With its line break: that of a row put in last counts as the one after the table.
        let lines = text.lineRange(for: range)
        guard NSUnionRange(changed, lines) == lines else { return false }
        if let old, isAllSelected(old) { return false }
        if old == nil, changed.length == 0 { return false }   // what stood beside it is gone
        // Through the delimiter row into other lines goes only a table put in at once, or a column.
        // Rows put in further down are a change of the table.
        let mark = table.delimiter
        if NSIntersectionRange(changed, mark).length == 0 || NSUnionRange(changed, mark) == mark { return true }
        return old.map { isOneColumnApart($0.kind, oldText, table) } == true
    }

    /// Before a change: what is put in then replaces the block.
    private func isAllSelected(_ block: NoteBlock) -> Bool {
        guard let selection, selection.length > 0 else { return false }
        return NSUnionRange(selection, block.range) == selection
    }

    private func isOneColumnApart(_ old: NoteBlock.Kind, _ oldText: NSString, _ new: Table) -> Bool {
        guard case .table(let old) = old, old.body.count == new.body.count else { return false }
        let a = old.header.cells.map(oldText.substring(with:)), b = new.header.cells.map(text.substring(with:))
        let (less, more) = a.count < b.count ? (a, b) : (b, a)
        return more.count == less.count + 1 && more.indices.contains { Array(more[..<$0] + more[($0 + 1)...]) == less }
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
        let idle = asking == nil && line.isEmpty
        var out: [NSRange] = [], from = 0
        for i in shown.indices {
            let lines = text.lineRange(for: shown[i].block.range)
            out += outdated(from: from, to: lines.location, storage, idle, heading: heading(above: i)) + outdated(i, lines, storage)
            // One that was left before its new picture was drawn looks as before: it isn't styled again, so this asks.
            ask(for: shown[i])
            from = NSMaxRange(lines)
        }
        out += outdated(from: from, to: text.length, storage, idle)
        // In order, and those that touch are one.
        return out.sorted { $0.location < $1.location }.reduce(into: []) { ranges, r in
            if let last = ranges.last, r.location <= NSMaxRange(last) { ranges[ranges.count - 1] = NSUnionRange(last, r) } else { ranges.append(r) }
        }
    }

    /// The marks in `r`, nil where there is none.
    private func marked(_ storage: NSTextStorage, in r: NSRange) -> [(mark: BlockMark?, range: NSRange)] {
        var out: [(BlockMark?, NSRange)] = []
        storage.enumerateAttribute(.wmBlock, in: r) { value, r, _ in out.append((value as? BlockMark, r)) }
        return out
    }

    /// Of block `i`, on the lines `all`: the rows that changed if it is an open table, else everything or nothing.
    private func outdated(_ i: Int, _ all: NSRange, _ storage: NSTextStorage) -> [NSRange] {
        let s = shown[i], isMath = if case .math = s.block.kind { true } else { false }
        let marks = marked(storage, in: all)
        let right: Bool
        switch state(i) {
        case .grid:
            // The header, the delimiter row, the other rows.
            guard let layout = s.layout, marks.count == layout.rowHeights.count + 1 else { return [all] }
            right = marks.enumerated().allSatisfy { n, m in
                guard case .row(let shown, let row)? = m.mark?.part else { return n == 1 && m.mark?.isHidden == true }
                return shown === layout && n != 1 && row == max(0, n - 1)
            }
        case .table:
            guard case .table(let table) = s.block.kind else { return [] }
            let lines = lines(table), current = currentLine(lines)
            return lines.enumerated().compactMap { n, line in
                if case .tableLine(let first, let last, let tinted)? = (storage.attribute(.wmBlock, at: line.location, effectiveRange: nil) as? BlockMark)?.part,
                   (first, last, tinted) == (n == 0, n == lines.count - 1, n == current) { return nil }
                return text.lineRange(for: line)
            }
        case .plainTable: return marks.filter { $0.mark?.isPlain != true }.map { text.lineRange(for: $0.range) }   // each on its own: there are many
        case .picture(let wanted):
            switch marks[0].mark?.part {
            case .fence(let p), .equation(let p): guard p.drawing.page === wanted.page else { return [all] }
            default: return [all]
            }
            right = marks.dropFirst().allSatisfy { $0.mark?.isHidden == true }
        case .source(let below):
            // A formula's source has a look of its own, a diagram's is the editor's. Only the last line has something under it.
            let last = text.lineRange(for: NSRange(location: NSMaxRange(s.block.range), length: 0)).location
            right = marks.allSatisfy { mark, r in
                guard let below, NSMaxRange(r) == NSMaxRange(all) else { return isMath ? mark?.isPlain == true && mark?.below == nil : mark == nil }
                return r.location == last && mark?.isPlain == true && mark?.below?.shows(below) == true
            }
        }
        return right ? [] : [all]
    }

    /// Of the lines between two blocks: formulas that opened, closed or got their picture, and lines that
    /// were in a block. `idle`: nothing is in line, so a formula without a picture isn't either. `heading`: the last line.
    private func outdated(from: Int, to: Int, _ storage: NSTextStorage, _ idle: Bool, heading: NSRange? = nil) -> [NSRange] {
        guard from < to else { return [] }
        let marks = marked(storage, in: NSRange(location: from, length: to - from))
        let room = heading.map { _ in NSRange(location: to - 1, length: 1) }
        let bare = heading.flatMap { marks.last?.mark?.isPlain == true ? nil : $0 }
        return (bare.map { [$0] } ?? []) + marks.compactMap { mark, r in
            guard let mark, !(mark.isPlain && r == room) else { return nil }
            // Half of a formula isn't one.
            if case .formula(let key, let picture, let failed) = mark.part, r.length == key.source.utf16.count + 2 {
                let open = isOpen(r)
                if idle, !open { ask(key) }
                switch known(key) {
                case .failed: if failed { return nil }
                case .drawing(let wanted) where !open: if picture?.drawing.page === wanted.page { return nil }
                default: if picture == nil, !failed { return nil }
                }
            }
            return text.paragraphRange(for: r)
        }
    }

    // MARK: Lining up

    /// The command that lines up a table the person changed and has left, once. For the next turn of the
    /// main loop after `select`, as an undo step of its own.
    public func lineUpAfterLeaving(_ text: String, selection: NSRange) -> TextCommand? {
        guard shown.contains(where: { $0.before != nil }), self.text.isEqual(flat(text as NSString)) else { return nil }
        for i in shown.indices where shown[i].before != nil && !touches(shown[i].block.range) {
            shown[i].before = nil
            guard let command = lineUp(text, tableAt: shown[i].block.range.location, keeping: selection) else { continue }
            let range = NSRange(location: Int(command.edit.from), length: Int(command.edit.to - command.edit.from))
            linedUp = self.text.replacingCharacters(in: range, with: command.edit.insert) as NSString
            return command
        }
        return nil
    }

    // MARK: Headings

    /// The heading right above block `i`. It gets room under it, and a mark on its line break that says so.
    private func heading(above i: Int) -> NSRange? {
        let start = text.lineRange(for: shown[i].block.range).location
        guard start > 0, shown[i].closes, case let line = text.lineRange(for: NSRange(location: start - 1, length: 0)), text.character(at: line.location) == 35,   // #
              markdownRuns(text.substring(with: line)).contains(where: { if case .heading = $0.style { true } else { false } }) else { return nil }
        return line
    }

    private func addRoom(under heading: NSRange, _ storage: NSTextStorage) {
        let p = (storage.attribute(.paragraphStyle, at: heading.location, effectiveRange: nil) as? NSParagraphStyle ?? .default).mutableCopy() as! NSMutableParagraphStyle
        p.paragraphSpacing += BlockMark.gap
        storage.addAttribute(.paragraphStyle, value: p, range: heading)
        storage.addAttribute(.wmBlock, value: BlockMark(.plain, look), range: NSRange(location: NSMaxRange(heading) - 1, length: 1))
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
        // The page the pictures are drawn on didn't load. That says nothing about this one: the next change asks again.
        if case .failed = outcome, renderer.cached(key) == nil { return work() }
        pictures[key] = outcome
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
        guard !closed else { return }
        self.storage = storage
        read(storage.mutableString)
        let range = text.lineRange(for: clamped(range))
        var from = range.location
        for i in shown.indices {
            let lines = text.lineRange(for: shown[i].block.range)
            guard NSMaxRange(lines) > range.location, lines.location < NSMaxRange(range) else { continue }
            formulas(storage, from: from, to: lines.location)
            style(i, storage, in: range)
            from = NSMaxRange(lines)
        }
        formulas(storage, from: from, to: NSMaxRange(range))
        for i in shown.indices {
            if let heading = heading(above: i), NSIntersectionRange(heading, range).length > 0 { addRoom(under: heading, storage) }
        }
        // ponytail: pictures of formulas edited away stay until the whole note is restyled.
        if range.length == text.length { forgetPictures(storage) }
    }

    private func forgetPictures(_ storage: NSTextStorage) {
        var used = Set(shown.compactMap { key($0.block) })
        storage.enumerateAttribute(.wmBlock, in: NSRange(location: 0, length: storage.length)) { value, _, _ in
            if let mark = value as? BlockMark, case .formula(let key, _, _) = mark.part { used.insert(key) }
        }
        pictures = pictures.filter { key, _ in
            used.contains(key) || { used.contains($0) && pictures[$0] == nil }(Renderer.Key(kind: key.kind, source: key.source, dark: !key.dark))
        }
    }

    private func style(_ i: Int, _ storage: NSTextStorage, in range: NSRange) {
        let s = shown[i], state = state(i)
        ask(for: s)
        switch (state, s.block.kind) {
        case (.grid, .table(let table)): grid(table, layout(i, table), storage)
        case (.table, .table(let table)): source(lines(table), table: true, storage, in: range)
        case (.plainTable, .table(let table)): source(lines(table), table: false, storage, in: range)
        case (.picture(let drawing), let kind): close(s.block.range, kind, drawing, storage)
        case (.source(let below), let kind):
            if case .math = kind { equation(s.block.range, storage) }
            if let below = below.map(self.below) { add(below, under: s.block.range, storage) }
        default: break
        }
    }

    private func layout(_ i: Int, _ table: Table) -> TableLayout {
        if let known = shown[i].layout { return known }
        let new = TableLayout(table, in: text, look: look)
        measured += 1
        shown[i].layout = new
        return new
    }

    /// The grid shown for the table that starts at `offset`, for the tests.
    func layout(at offset: Int) -> TableLayout? { shown.first { $0.block.range.location == offset }?.layout }

    /// Closed tables that are wider than the text, for views that scroll. The lines draw the part that
    /// fits, so such a view needs a background of its own.
    public func wideTables() -> [(range: NSRange, layout: TableLayout)] {
        guard look.scrollsWideTables else { return [] }
        return shown.indices.compactMap { i in
            guard case .grid = state(i), let layout = shown[i].layout, layout.size.width > look.width else { return nil }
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
            if !open { ask(key) }
            let known = known(key)
            let failed = if case .failed = known { true } else { false }
            if failed { storage.addAttribute(.foregroundColor, value: PlatformColor.systemRed, range: r) }
            guard !open, case .drawing(let drawing) = known else {
                storage.addAttribute(.wmBlock, value: BlockMark(.formula(key, nil, failed: failed), look), range: r)
                continue
            }
            let font = storage.attribute(.font, at: r.location, effectiveRange: nil) as? PlatformFont ?? look.body
            let picture = Picture(drawing, look, scale: font.pointSize / 16)
            var hidden: [NSAttributedString.Key: Any] = [.font: Self.tiny, .foregroundColor: PlatformColor.clear, .paragraphStyle: style,
                                                         .wmBlock: BlockMark(.formula(key, picture, failed: false), look, carets: [1])]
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

    /// What is dropped on a closed block at `offset` goes here, to the block's end, after a `gap`. In the source, which
    /// nobody sees, it would break the block. Nil: it goes where it is dropped.
    public func dropPlace(_ offset: Int) -> Int? {
        guard let i = shown.firstIndex(where: { $0.block.range.location <= offset && offset <= NSMaxRange($0.block.range) }) else { return nil }
        switch state(i) {
        case .grid, .picture: return NSMaxRange(shown[i].block.range)
        case .table, .plainTable, .source: return nil
        }
    }

    /// Right under a table a line would be a row of it.
    public static let gap = "\n\n"
}

private extension NoteBlock.Kind {
    func isLike(_ other: Self) -> Bool {
        switch (self, other) {
        case (.table, .table), (.mermaid, .mermaid), (.math, .math): true
        default: false
        }
    }
}
