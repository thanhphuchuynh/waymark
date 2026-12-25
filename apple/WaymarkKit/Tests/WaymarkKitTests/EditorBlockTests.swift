import AppKit
import Testing
@testable import WaymarkKit

private extension NSAttributedString.Key { static let agent = NSAttributedString.Key("wmAgent") }

/// A picture of a size, for a `draw` of the test's own.
@MainActor private func picture(_ width: CGFloat = 40, _ height: CGFloat = 20, baseline: CGFloat? = nil) -> Renderer.Outcome {
    let data = NSMutableData()
    var box = CGRect(x: 0, y: 0, width: width, height: height)
    let context = CGContext(consumer: CGDataConsumer(data: data)!, mediaBox: &box, nil)!
    context.beginPDFPage(nil)
    context.setFillColor(CGColor(red: 1, green: 0, blue: 0, alpha: 1))
    context.fill(box)
    context.endPDFPage()
    context.closePDF()
    return .drawing(.init(pdf: data as Data, size: box.size, baseline: baseline ?? height * 0.75)!)
}

@MainActor private func soon(_ done: () -> Bool) async -> Bool {
    // Every picture waits its turn on the main actor a few times, behind all the other suites.
    let end = ContinuousClock.now + .seconds(180)
    while !done() {
        if ContinuousClock.now > end { return false }
        try? await Task.sleep(for: .milliseconds(5))
    }
    return true
}

/// What the renderer was asked for.
@MainActor private final class Asked {
    var keys: [Renderer.Key] = []
    var sources: [String] { keys.map(\.source) }
}

/// An editor without a view: it styles as the Mac's and the iPhone's do, over a real text layout.
@MainActor private final class Editor {
    let content = NSTextContentStorage(), layout = NSTextLayoutManager()
    let renderer: Renderer, blocks: EditorBlocks
    let asked = Asked()
    var agentLines: Set<Int> = []
    /// As while an input method composes: what `onChange` says is left aside.
    var composing = false
    private(set) var restyled: [NSRange] = []

    static let body = NSFont.systemFont(ofSize: 15), mono = NSFont.monospacedSystemFont(ofSize: 13.5, weight: .regular)
    static let paragraph: NSParagraphStyle = {
        let p = NSMutableParagraphStyle()
        p.lineHeightMultiple = 1.65
        return p
    }()

    static func look(width: CGFloat = 590, phone: Bool = false, dark: Bool = false, size: CGFloat = 15) -> BlockLook {
        BlockLook(body: .systemFont(ofSize: size), mono: .monospacedSystemFont(ofSize: size * 0.9, weight: .regular), width: width, dark: dark,
                  scrollsWideTables: phone, hint: phone ? nil : "Tab next cell") { run, font in
            switch run.style {
            case .mark: [.foregroundColor: NSColor.tertiaryLabelColor]
            case .heading: [.font: NSFont.systemFont(ofSize: 24, weight: .bold)]
            case .bold: [.font: NSFontManager.shared.convert(font, toHaveTrait: .boldFontMask)]
            case .code, .codeBlock, .math: [.font: Self.mono]
            case .link(let url): [.foregroundColor: NSColor.linkColor, .link: URL(string: url) as Any]
            case .image: [.font: NSFont.systemFont(ofSize: 12), NSAttributedString.Key("wmImage"): "hash"]
            default: [:]
            }
        }
    }

    init(_ text: String, width: CGFloat = 590, phone: Bool = false, caret: NSRange? = nil,
         draw: @escaping @MainActor (Renderer.Key) async -> Renderer.Outcome = { _ in picture() }) {
        let asked = asked
        renderer = Renderer { key in
            await MainActor.run { asked.keys.append(key) }
            return await draw(key)
        }
        var change: ([NSRange]) -> Void = { _ in }
        blocks = EditorBlocks(renderer: renderer, look: Self.look(width: width, phone: phone)) { change($0) }
        content.addTextLayoutManager(layout)
        layout.textContainer = NSTextContainer(size: CGSize(width: width + 10, height: 0))
        storage.setAttributedString(NSAttributedString(string: text))
        change = { [weak self] in if let self, !composing { restyle($0) } }
        _ = blocks.textChanged(text, byUser: false)
        _ = blocks.select(caret, in: text)
        restyleAll()
    }

    var storage: NSTextStorage { content.textStorage! }
    var text: String { storage.string }
    var all: NSRange { NSRange(location: 0, length: storage.length) }

    func restyleAll() { restyle([all]) }

    func restyle(_ ranges: [NSRange]) {
        restyled += ranges
        let text = text
        storage.beginEditing()
        for range in ranges {
            storage.setAttributes([.font: Self.body, .foregroundColor: NSColor.labelColor, .paragraphStyle: Self.paragraph], range: range)
            for run in markdownRuns(text, in: range) {
                let r = NSIntersectionRange(run.range, range)
                guard r.length > 0 else { continue }
                let font = storage.attribute(.font, at: r.location, effectiveRange: nil) as! NSFont
                storage.addAttributes(blocks.look.attributes(run, font), range: r)
            }
            var i = 0
            (text as NSString).enumerateSubstrings(in: all, options: [.byLines, .substringNotRequired]) { _, line, _, _ in
                let r = NSIntersectionRange(line, range)
                if self.agentLines.contains(i), r.length > 0 { self.storage.addAttribute(.agent, value: true, range: r) }
                i += 1
            }
            blocks.style(storage, in: range)
        }
        storage.endEditing()
    }

    /// Moves the selection as a click or an arrow key does; the lines that were restyled for it.
    @discardableResult func select(_ location: Int?, _ length: Int = 0) -> [NSRange] {
        let ranges = blocks.select(location.map { NSRange(location: $0, length: length) }, in: text)
        restyle(ranges)
        return ranges
    }

    /// Replaces text and puts the caret behind it, in the order AppKit and UIKit tell about it.
    @discardableResult func edit(_ range: NSRange, _ insert: String, byUser: Bool = true, caret: Int? = nil) -> [NSRange] {
        let old = text
        storage.replaceCharacters(in: range, with: insert)
        let edited = NSRange(location: range.location, length: insert.utf16.count)
        let new = text
        let moved = blocks.select(NSRange(location: caret ?? NSMaxRange(edited), length: 0), in: new)
        let ranges = moved + blocks.textChanged(new, byUser: byUser)
        restyle([restyleRange(old: old, new: new, edited: edited)] + ranges)
        return ranges
    }

    func type(_ insert: String, at location: Int) { edit(NSRange(location: location, length: 0), insert) }

    func apply(_ command: TextCommand, byUser: Bool = true) {
        edit(NSRange(location: Int(command.edit.from), length: Int(command.edit.to - command.edit.from)), command.edit.insert,
             byUser: byUser, caret: command.selection.location)
    }

    func find(_ s: String) -> Int { (text as NSString).range(of: s).location }
    func end(_ s: String) -> Int { NSMaxRange((text as NSString).range(of: s)) }

    // MARK: What the layout made of it

    var fragments: [NSTextLayoutFragment] {
        layout.ensureLayout(for: layout.documentRange)   // without it, what is under a changed line stays where it was
        var out: [NSTextLayoutFragment] = []
        layout.enumerateTextLayoutFragments(from: nil, options: [.ensuresLayout]) { out.append($0); return true }
        return out
    }
    func start(_ f: NSTextLayoutFragment) -> Int { content.offset(from: content.documentRange.location, to: f.rangeInElement.location) }
    func fragment(at offset: Int) -> NSTextLayoutFragment { fragments.last { start($0) <= offset }! }
    var height: CGFloat { fragments.last!.layoutFragmentFrame.maxY }

    /// Whether the line at `offset` is hidden or drawn over: its own text can't be seen.
    func isClosed(_ offset: Int) -> Bool { storage.attribute(.foregroundColor, at: offset, effectiveRange: nil) as? NSColor == .clear }
    func color(_ offset: Int) -> NSColor? { storage.attribute(.foregroundColor, at: offset, effectiveRange: nil) as? NSColor }

    /// All fragments drawn into a bitmap, the text and then what the blocks add; each fragment on a
    /// clear layer of its own, as the text views do it.
    func drawn(scale: CGFloat = 1, background: NSColor = .white) -> NSBitmapImageRep {
        let size = CGSize(width: layout.textContainer!.size.width, height: ceil(height) + 20)
        let context = CGContext(data: nil, width: Int(size.width * scale), height: Int(size.height * scale), bitsPerComponent: 8, bytesPerRow: 0,
                                space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        context.setFillColor(background.cgColor)
        context.fill(CGRect(x: 0, y: 0, width: size.width * scale, height: size.height * scale))
        context.scaleBy(x: scale, y: -scale)
        context.translateBy(x: 0, y: -size.height)
        for f in fragments {
            context.beginTransparencyLayer(auxiliaryInfo: nil)
            NSAppearance(named: blocks.look.dark ? .darkAqua : .aqua)!.performAsCurrentDrawingAppearance {
                f.draw(at: f.layoutFragmentFrame.origin, in: context)
                MainActor.assumeIsolated { drawBlock(f, at: f.layoutFragmentFrame.origin, in: context) }
            }
            context.endTransparencyLayer()
        }
        return NSBitmapImageRep(cgImage: context.makeImage()!)
    }
}

private let table = "| Name | Speed |\n|---|--:|\n| laptop | 40 ms |\n| phone | 95 ms |"
private let diagram = "```mermaid\ngraph TD\n  A --> B\n```"

@MainActor @Suite struct EditorBlockTests {
    // MARK: The layout

    @Test func closedCodeLinesTakeNoRoom() async {
        let code = (0..<100).map { "  a\($0)[Khởi động 你好 👨‍👩‍👧 \(String(repeating: "long ", count: 60))] --> a\($0 + 1)" }
        for eol in ["\n", "\r\n"] {
            let short = Editor("before\(eol)```mermaid\(eol)```\(eol)after") { _ in picture(300, 200) }
            let long = Editor("before\(eol)```mermaid\(eol)\(code.joined(separator: eol))\(eol)```\(eol)after") { _ in picture(300, 200) }
            #expect(await soon { short.isClosed(short.end("mermaid")) && long.isClosed(long.end("mermaid")) })
            #expect(long.height - short.height < 5)
            #expect(long.fragments.dropFirst(2).dropLast().allSatisfy { $0.textLineFragments.count == 1 })
            #expect(long.height > 200)   // the picture has its room
        }
    }

    @Test func aGridRowIsAsTallAsItsTallestCell() throws {
        let words = String(repeating: "word ", count: 400)
        let e = Editor("before\n| a | b |\n|---|---|\n| \(words)| x |\n| 你好 | 👨‍👩‍👧 |\n||\n\nafter")
        let layout = try #require(e.blocks.layout(at: e.find("| a")))
        let rows = e.fragments.dropFirst()
        #expect(layout.rowHeights.count == 4 && layout.rowHeights[1] > 100)
        #expect(abs(layout.size.width - 590) < 0.5 && abs(layout.size.height - layout.rowHeights.reduce(0, +)) < 0.5)
        let shown = [0, 2, 3, 4].map { rows[rows.startIndex + $0].layoutFragmentFrame.height }
        for (got, wanted) in zip(shown, layout.rowHeights) { #expect(abs(got - wanted) < 0.5) }
        #expect(rows[rows.startIndex + 1].layoutFragmentFrame.height < 0.05)   // the delimiter row
    }

    /// Where the letter after the formula starts, against where the one before it ends.
    @Test func aClosedFormulaLeavesRoomForItsPicture() async {
        func x(_ e: Editor, _ offset: Int) -> CGFloat { e.fragments[0].textLineFragments[0].locationForCharacter(at: offset).x }
        for (tex, width) in [("x", 4), ("x", 60), (#"\frac{a}{b} + c - d"#, 200), ("a|b", 90), ("ệ🙂", 30)] as [(String, CGFloat)] {
            let e = Editor("so $\(tex)$ is it") { _ in picture(width * 16 / 15, 16) }
            #expect(await soon { e.isClosed(3) })
            let end = 3 + tex.utf16.count + 2
            #expect(abs(x(e, end) - x(e, 3) - width) < 0.5, "\(tex)")
            let bounds = blockBounds(e.fragments[0])!
            #expect(abs(bounds.minX - x(e, 3)) < 0.5 && abs(bounds.width - width) < 0.5)
        }
    }

    @Test func aFormulaTallerThanItsLineMakesRoom() async {
        let words = String(repeating: "word ", count: 40)
        let e = Editor("\(words)$x$ \(words)\nnext") { _ in picture(40, 64, baseline: 40) }   // next to 15 pt text: 60, 37.5
        let plain = Editor("\(words)xx \(words)\nnext").fragments[0].textLineFragments[0].typographicBounds.height
        #expect(await soon { e.isClosed(e.find("$x")) })
        let first = e.fragments[0], bounds = blockBounds(first)!
        #expect(abs(bounds.height - 60) < 0.5 && plain < 40)
        // It stays clear of the lines above and below it, and of the next paragraph.
        let lines = first.textLineFragments, line = lines.first { $0.typographicBounds.contains(CGPoint(x: bounds.midX, y: bounds.midY)) }!
        let i = lines.firstIndex(of: line)!
        func baseline(_ l: NSTextLineFragment) -> CGFloat { l.typographicBounds.minY + l.glyphOrigin.y }
        #expect(bounds.minY >= baseline(lines[i - 1]) + 3)
        if i + 1 < lines.count { #expect(bounds.maxY <= baseline(lines[i + 1]) - 14) }
        #expect(bounds.maxY <= first.layoutFragmentFrame.height + 0.5)
        // A small one leaves the lines as they are.
        let small = Editor("\(words)$x$ \(words)\nnext") { _ in picture(10, 18, baseline: 13) }
        #expect(await soon { small.isClosed(small.find("$x")) })
        #expect(small.fragments[0].textLineFragments.allSatisfy { abs($0.typographicBounds.height - plain) < 0.5 })
    }

    @Test func aFormulaIsNeverWiderThanTheTextAndMovesToTheNextLineWhole() async {
        for lead in stride(from: 0, through: 80, by: 5) {
            for width in [80, 900] as [CGFloat] {
                let e = Editor(String(repeating: "ab ", count: lead) + #"$\alpha - b + c$, more"#) { _ in picture(width, 18) }
                #expect(await soon { e.isClosed(e.find("$")) })
                let bounds = blockBounds(e.fragments[0])!
                #expect(bounds.minX >= -0.5 && bounds.maxX <= 590.5, "\(lead) \(width)")
            }
        }
    }

    @Test func aDollarInCodeIsNoFormula() async {
        for code in ["```\n$x$\n```\n", "~~~sh\necho $a $b$\n~~~\n", "\(diagram.replacing("A -->", with: "A[$x$] -->"))\n", "```\n$x$ never ends"] {
            let e = Editor("\(code)\nthen $y$", caret: NSRange(location: 0, length: 0))
            try? await Task.sleep(for: .milliseconds(50))
            #expect(e.asked.sources.allSatisfy { $0 == "y" || $0.hasPrefix("graph") }, "\(code)")
        }
    }

    // MARK: What is open

    @Test func stylingNeverChangesTheText() async throws {
        struct Case: Decodable { let text: String }
        var url = URL(filePath: #filePath)
        for _ in 0..<5 { url.deleteLastPathComponent() }
        let cases = try JSONDecoder().decode([Case].self, from: Data(contentsOf: url.appending(path: "app/src/test/cases/blocks.json")))
        #expect(cases.count > 50)
        for c in cases {
            let e = Editor(c.text), units = Array(c.text.utf16)
            for caret in [nil, 0, units.count / 2, units.count] as [Int?] {
                e.select(caret)
                await Task.yield()
                #expect(Array(e.text.utf16) == units)
                _ = e.drawn()
            }
            e.blocks.showsAllSource = true
            e.restyleAll()
            #expect(Array(e.text.utf16) == units)
        }
    }

    @Test func theBlockWithTheCaretIsOpen() {
        let text = "a\n\(table)\n\nb\n\(table)\n\nc\n\(table)\n\nx"
        let e = Editor(text)
        let s = text as NSString
        let tables = noteBlocks(text).map(\.range)
        func open() -> [Int] { tables.indices.filter { !e.isClosed(tables[$0].location) } }
        #expect(tables.count == 3 && open() == [])
        #expect(e.blocks.openTable == nil)
        e.select(tables[0].location - 1); #expect(open() == [])
        e.select(tables[0].location); #expect(open() == [0])
        #expect(e.blocks.openTable?.header.line.location == tables[0].location)
        e.select(NSMaxRange(tables[0])); #expect(open() == [0])
        e.select(NSMaxRange(tables[0]) + 1); #expect(open() == [])
        e.select(tables[1].location + 20); #expect(open() == [1])
        // Around the middle one, an end in each of the others.
        e.select(tables[0].location + 5, tables[2].location + 9 - tables[0].location - 5); #expect(open() == [0, 2])
        #expect(e.blocks.openTable?.header.line.location == tables[0].location)
        e.select(0, s.length); #expect(open() == [])
        e.select(tables[1].location + 20); e.select(nil); #expect(open() == [])
        #expect(e.blocks.openTable == nil)
        e.blocks.showsAllSource = true
        e.restyleAll()
        #expect(open() == [0, 1, 2])
        e.blocks.showsAllSource = false
        e.restyleAll()
        #expect(open() == [])
    }

    @Test func theCaretOpensAFormula() async {
        let e = Editor("one $a$ two $b$\nthree $c$")
        #expect(await soon { ["$a", "$b", "$c"].allSatisfy { e.isClosed(e.find($0)) } })
        let first = NSRange(location: 0, length: e.find("three")), second = NSRange(location: e.find("three"), length: 9)
        #expect(e.select(e.find("$a")) == [first])
        #expect(!e.isClosed(4) && e.isClosed(e.find("$b")) && e.color(4) == .tertiaryLabelColor)
        #expect(e.select(e.end("$a$")) == [])
        #expect(e.select(e.end("$a$") + 1) == [first])
        #expect(e.isClosed(4))
        #expect(e.select(e.find("$b")) == [first])
        #expect(e.select(e.find("$c") + 1) == [first, second])
        #expect(e.select(nil) == [second])
        #expect(e.asked.keys.count == 3)
    }

    @Test func movingTheCaretRestylesOnlyWhatChanged() {
        let e = Editor("a\n\(table)\n\nb\n\(table)\nx")
        let ranges = noteBlocks(e.text).map { (e.text as NSString).lineRange(for: $0.range) }
        #expect(e.select(ranges[0].location + 2) == [ranges[0]])
        #expect(e.select(ranges[1].location + 2) == ranges)
        #expect(e.select(ranges[1].location + 3) == [])
        // Within a table: the two rows whose tint changes.
        let lines = [0, 2].map { i in
            let t = e.blocks.openTable!
            return (e.text as NSString).lineRange(for: [t.header.line, t.delimiter, t.body[0].line][i])
        }
        #expect(e.select(lines[1].location + 1) == lines)
        #expect(e.select(0) == [ranges[1]])
        #expect(e.select(1) == [])
        // Already right: nothing is named again.
        #expect(e.blocks.select(NSRange(location: 1, length: 0), in: e.text) == [])
        #expect(e.blocks.textChanged(e.text, byUser: true) == [])
    }

    @Test func aBlockThatEndsGivesItsLinesBack() async {
        for (text, cut) in [("a\n\(diagram)\n\nb", "```\n\nb"), ("a\n$$\nx\ny\n$$\n\nb", "$$\n\nb"), ("a\n\(table)\n\nb", "|---|--:|")] {
            let e = Editor(text)
            #expect(await soon { e.isClosed(e.find("a\n") + 2) })
            // Not by the caret's own doing: a change that came from elsewhere.
            e.edit(NSRange(location: e.find(cut), length: cut.utf16.count - 3), "", byUser: false, caret: 0)
            #expect(noteBlocks(e.text).isEmpty)
            let whole = NSRange(location: 0, length: e.storage.length)
            e.storage.enumerateAttribute(.wmBlock, in: whole) { value, _, _ in #expect(value == nil) }
            e.storage.enumerateAttribute(.foregroundColor, in: whole) { value, _, _ in #expect(value as? NSColor != .clear) }
        }
    }

    @Test func tablesOver200RowsStaySource() {
        let row = "\n| x | y |"
        for (rows, grid) in [(200, true), (201, false)] {
            let e = Editor("| a | b |\n|---|---|" + String(repeating: row, count: rows) + "\n\nend")
            #expect(e.isClosed(0) == grid)
            e.type("z", at: 3)
            e.select(e.storage.length)
            #expect((e.blocks.lineUpAfterLeaving(e.text, selection: NSRange(location: e.storage.length, length: 0)) != nil) == grid)
        }
    }

    /// A row that TextKit has in one paragraph with the next, or cells that can't be narrower: the source stays.
    @Test func whatCantBeAGridStaysSource() {
        #expect(!Editor("| a | b |\u{2028}|---|---|\u{2028}| 1 | 2 |").isClosed(0))
        #expect(!Editor("x\u{2028}| a | b |\n|---|---|\n| 1 | 2 |").isClosed(2))
        let many = "|" + String(repeating: "a|", count: 30) + "\n|" + String(repeating: "-|", count: 30)
        #expect(!Editor(many).isClosed(0) && Editor(many, phone: true).isClosed(0))
    }

    // MARK: Pictures

    @Test func threeHundredFormulasAreDrawnOnceEach() async {
        let text = (0..<300).map { "so $x_{\($0)}$ is" }.joined(separator: "\n")
        let e = Editor(text)
        #expect(await soon { (0..<300).allSatisfy { e.isClosed(e.find("$x_{\($0)}")) } })
        #expect(e.asked.sources == (0..<300).map { "x_{\($0)}" })   // from the top
        let before = e.restyled.count
        try? await Task.sleep(for: .milliseconds(50))
        #expect(e.restyled.count == before)   // settled
        e.restyleAll()
        e.select(0)
        #expect(e.asked.keys.count == 300 && e.isClosed(e.find("$x_{7}")))
    }

    @Test func aPictureThatArrivesRestylesOnlyItsLines() async {
        let e = Editor("a\n\(diagram)\nb\n\nso $x$ is\n\nand $y$ and $x$\n")
        #expect(await soon { e.isClosed(e.find("$y")) })
        let s = e.text as NSString
        #expect(e.restyled.count == 5 && !e.restyled.dropFirst().contains(e.all))
        #expect(e.restyled[1] == s.lineRange(for: s.range(of: diagram)))
        #expect(e.restyled[2] == s.lineRange(for: s.range(of: "$x$ is")))
        #expect(e.restyled[3] == s.lineRange(for: s.range(of: "$y$")) && e.restyled[4] == e.restyled[3])
    }

    @Test func anOpenDiagramIsDrawnOnceAfterThePause() async {
        let e = Editor("\(diagram)\n\nend") { key in picture(CGFloat(100 + key.source.count), 50) }
        #expect(await soon { e.isClosed(0) })
        e.blocks.pause = .milliseconds(150)
        e.select(e.end("--> B"))
        #expect(!e.isClosed(0) && e.asked.keys.count == 1)
        func shown() -> CGFloat? { blockBounds(e.fragment(at: e.find("\n```\n") + 1))?.width }
        let last = shown()
        #expect(last != nil)
        for _ in 0..<10 {
            e.type("b", at: e.end("--> B"))
            #expect(e.asked.keys.count == 1 && shown() == last)
            await Task.yield()
        }
        #expect(await soon { shown() != last })
        #expect(e.asked.sources.last == "graph TD\n  A --> Bbbbbbbbbbb" && e.asked.keys.count == 2)
        try? await Task.sleep(for: .milliseconds(300))
        #expect(e.asked.keys.count == 2)
        // Left before the pause is over: asked for at once.
        e.blocks.pause = .seconds(60)
        e.type("c", at: e.end("--> B"))
        e.select(e.storage.length)
        #expect(await soon { e.isClosed(0) })
        #expect(e.asked.keys.count == 3)
    }

    @Test func aBrokenDiagramShowsItsSourceAndMessage() async {
        for text in ["a\n\(diagram)", "a\n$$\n\\frac{\n$$", "a\n$$\\frac{$$"] {
            let e = Editor(text) { _ in .failed("Parse error on line 2") }
            #expect(await soon { blockBounds(e.fragments.last!) != nil })
            for caret in [nil, 0, 5] as [Int?] {
                e.select(caret)
                #expect(!e.isClosed(2) && !e.isClosed(e.storage.length - 1))
                let last = e.fragments.last!, bounds = blockBounds(last)!
                #expect(bounds.minY >= last.textLineFragments[0].typographicBounds.maxY)
                // Under a last line without a line break TextKit leaves the room out: the text views add it.
                let room = (e.storage.attribute(.paragraphStyle, at: e.storage.length - 1, effectiveRange: nil) as! NSParagraphStyle).paragraphSpacing
                #expect(bounds.maxY <= last.textLineFragments[0].typographicBounds.maxY + room)
                #expect(reds(e.drawn(), below: last.layoutFragmentFrame.minY + bounds.minY) > 20)
            }
            #expect(e.asked.keys.count == 1)
        }
    }

    @Test func aBrokenFormulaIsRed() async {
        let e = Editor("so $\\frac{$ is") { _ in .failed("Unexpected end of input") }
        #expect(await soon { e.color(4) == .systemRed })
        #expect(e.color(3) == .systemRed && e.color(0) == .labelColor && blockBounds(e.fragments[0]) == nil)
        #expect(e.fragments[0].layoutFragmentFrame.height < 40)
    }

    @Test func darkModeKeepsThePictureUntilTheNewOne() async {
        let e = Editor("\(diagram)\n\nso $x$ is\n")
        #expect(await soon { e.isClosed(0) && e.isClosed(e.find("$x")) })
        let height = e.height
        e.blocks.look = Editor.look(dark: true)
        e.restyleAll()
        #expect(e.isClosed(0) && e.isClosed(e.find("$x")) && e.height == height)
        #expect(await soon { e.asked.keys.count == 4 })
        #expect(e.asked.keys.map(\.dark) == [false, false, true, true])
    }

    // MARK: Locks

    /// A lock of another note: nil comes once at the lock, and again when that note is gone.
    @Test func aLockOfAnotherNoteOnlyDelaysThePictures() async {
        var gate: [CheckedContinuation<Void, Never>] = []
        let e = Editor("so $x$ is\n\nand $y$") { _ in
            if gate.count < 3 { await withCheckedContinuation { gate.append($0) } }
            return picture()
        }
        for asked in 1...3 {
            #expect(await soon { gate.count == asked })
            if asked < 3 { e.renderer.drop() }
        }
        gate.forEach { $0.resume() }
        #expect(await soon { e.isClosed(3) && e.isClosed(e.find("$y")) })
        #expect(e.asked.sources == ["x", "x", "x", "y"])
    }

    @Test func aLockedNoteAsksForNothing() async {
        var gate: CheckedContinuation<Void, Never>?
        let e = Editor("so $x$ is\n\nand $y$") { _ in
            await withCheckedContinuation { gate = $0 }
            return picture()
        }
        #expect(await soon { gate != nil })
        e.blocks.isReadable = { false }
        e.renderer.drop()
        try? await Task.sleep(for: .milliseconds(50))
        e.restyleAll()
        gate?.resume()
        try? await Task.sleep(for: .milliseconds(50))
        #expect(e.asked.sources == ["x"] && !e.isClosed(3))
        // Its key is back.
        e.blocks.isReadable = { true }
        gate = nil
        e.restyleAll()
        #expect(await soon { gate != nil })
        #expect(e.asked.sources == ["x", "x"])
        gate?.resume()
    }

    @Test func aClosedEditorAsksForNothingAndForgets() async {
        let e = Editor("\(diagram)\n\nso $x$ and $y$\n") { _ in
            try? await Task.sleep(for: .milliseconds(30))
            return picture()
        }
        e.blocks.pause = .milliseconds(20)
        e.type("x", at: e.end("--> B"))
        e.blocks.close()
        let restyled = e.restyled.count
        try? await Task.sleep(for: .milliseconds(200))
        #expect(e.asked.keys.count <= 1 && e.restyled.count == restyled)
        #expect(e.blocks.openTable == nil && e.blocks.holdsNothing)
    }

    /// While an input method composes, the text view can't be restyled: the lines are named again after it.
    @Test func aPictureThatComesWhileComposingIsShownAfterwards() async {
        let e = Editor("\(diagram)\n\nso $x$ is\n\nend")
        e.composing = true
        #expect(await soon { e.asked.keys.count == 2 && e.renderer.drawn == 2 })
        try? await Task.sleep(for: .milliseconds(20))
        #expect(!e.isClosed(0) && !e.isClosed(e.find("$x")))
        e.composing = false
        e.type("đ", at: e.storage.length)
        #expect(e.isClosed(0) && e.isClosed(e.find("$x")))
    }

    // MARK: Lining up

    @Test func onlyATableYouEditedLinesUp() throws {
        let e = Editor("a\n\(table)\n\nb")
        func leave() -> TextCommand? {
            let end = NSRange(location: e.storage.length, length: 0)
            e.select(end.location)
            return e.blocks.lineUpAfterLeaving(e.text, selection: end)
        }
        e.select(e.find("laptop"))
        #expect(leave() == nil)
        // From sync or an agent, with the caret in it.
        e.select(e.find("laptop"))
        e.edit(NSRange(location: e.find("laptop"), length: 0), "my ", byUser: false)
        #expect(leave() == nil)
        // Still in it: nothing yet.
        e.type("!", at: e.end("phone"))
        #expect(e.blocks.lineUpAfterLeaving(e.text, selection: NSRange(location: e.end("phone!"), length: 0)) == nil)
        let command = try #require(leave())
        #expect(command.edit.insert.contains("| my laptop |") && command.edit.insert.contains("| phone!    |"))
        #expect(e.blocks.lineUpAfterLeaving(e.text, selection: NSRange(location: e.storage.length, length: 0)) == nil)
        e.apply(command)
        #expect(command.selection.location == e.storage.length)   // the caret stays behind the "b"
        // Lining up isn't an edit of yours, and what comes from elsewhere afterwards isn't either.
        e.select(e.find("laptop"))
        #expect(leave() == nil)
        e.type("!", at: e.end("phone!"))
        e.apply(try #require(leave()))
        e.edit(NSRange(location: e.find("laptop"), length: 0), "all ", byUser: false)
        #expect(leave() == nil)
    }

    @Test func whatDoesntChangeATableDoesntLineItUp() {
        let e = Editor("a\n\(table)\n\nb")
        func left() -> TextCommand? { e.blocks.lineUpAfterLeaving(e.text, selection: NSRange(location: e.storage.length, length: 0)) }
        // Enter, Space and Backspace on the blank line under it.
        let under = e.end("95 ms |") + 1
        e.type("\n", at: under)
        e.type(" ", at: under)
        e.edit(NSRange(location: under, length: 1), "", caret: under)
        e.edit(NSRange(location: under - 1, length: 1), "", caret: under - 1)
        e.select(e.storage.length)
        #expect(left() == nil)
        // Typed and taken out again, by hand and with ⌘Z.
        for byUser in [true, false] {
            e.type("x", at: e.end("laptop"))
            e.edit(NSRange(location: e.end("laptop"), length: 1), "", byUser: byUser)
            e.select(e.storage.length)
            #expect(left() == nil)
        }
        // A table put in at once: pasted, or by Insert Table. Then typed in.
        e.type("\n\n| p | q |\n|-|-|\n| 1 | 2 |", at: e.storage.length)
        e.select(0)
        #expect(left() == nil)
        e.type("0", at: e.end("| 1"))
        e.select(0)
        #expect(left() != nil)
        // A list ends above an agent's table: the change makes it one, but nobody was in it.
        let list = Editor("- item\n\(table)\n\nb")
        #expect(noteBlocks(list.text).isEmpty)
        list.edit(NSRange(location: 6, length: 1), "\n\n")
        list.edit(NSRange(location: 0, length: 1), "", caret: 0)
        #expect(noteBlocks(list.text).count == 1)
        #expect(list.blocks.lineUpAfterLeaving(list.text, selection: NSRange(location: 0, length: 0)) == nil)
    }

    @Test func aTableTypedByHandLinesUp() {
        let e = Editor("")
        for c in "| a | b |\n|--|--|\n| long | 1 |\n\nx" { e.type(String(c), at: e.storage.length) }
        #expect(e.blocks.lineUpAfterLeaving(e.text, selection: NSRange(location: e.storage.length, length: 0))?.edit.insert.contains("| a    |") == true)
    }

    @Test func undoingALineUpDoesNotRedoIt() throws {
        let e = Editor("a\n\(table)\n\nb")
        func leave() -> TextCommand? {
            e.select(0)
            return e.blocks.lineUpAfterLeaving(e.text, selection: NSRange(location: 0, length: 0))
        }
        e.type("!", at: e.end("phone"))
        let typed = e.text
        let command = try #require(leave())
        e.apply(command)
        // ⌘Z takes back the lining up, with the caret in the table again.
        let back = singleEdit(from: e.text, to: typed)!
        e.edit(NSRange(location: Int(back.from), length: Int(back.to - back.from)), back.insert, byUser: false, caret: e.find("laptop"))
        #expect(e.text == typed && leave() == nil)
        // Typing again is an edit again.
        e.type("!", at: e.end("phone!"))
        #expect(leave() != nil)
    }

    /// The iPhone's keyboard goes away: nothing is open, though the selection is where it was.
    @Test func losingTheSelectionIsLeaving() {
        let e = Editor("a\n\(table)\n\nb", phone: true)
        e.type("!", at: e.end("phone"))
        let caret = NSRange(location: e.end("phone!"), length: 0)
        #expect(e.blocks.lineUpAfterLeaving(e.text, selection: caret) == nil)
        e.select(nil)
        let command = e.blocks.lineUpAfterLeaving(e.text, selection: caret)
        #expect(command != nil)
        if let command { e.apply(command); #expect(command.selection.location == e.end("phone!")) }
    }

    // MARK: Clicks

    @Test func aClickFindsItsCell() async throws {
        let e = Editor("a\n\(table)\n| short |\n\n\(diagram)\n\n$$\n  x\n$$\n\n$$y$$\n\nso $z$ is")
        #expect(await soon { e.isClosed(e.find("$z")) })
        let layout = try #require(e.blocks.layout(at: 2))
        // The third row shown is the second of the body: "phone".
        let row = e.fragment(at: e.find("| phone")), second = CGPoint(x: layout.size.width - 20, y: 10)
        #expect(e.blocks.caret(at: second, in: row) == e.end("95 ms"))
        #expect(e.blocks.caret(at: CGPoint(x: 20, y: 10), in: row) == e.end("phone"))
        #expect(e.blocks.caret(at: CGPoint(x: -8, y: 10), in: row) == e.end("phone"))   // beside the grid
        #expect(e.blocks.caret(at: second, in: e.fragment(at: e.find("| short"))) == e.end("| short |"))   // no such cell
        let whole = CGPoint(x: layout.size.width - 20, y: layout.rowHeights[0] + layout.rowHeights[1] + 10)
        #expect(layout.cell(at: whole)! == (row: 2, column: 1) && layout.cell(at: CGPoint(x: -1, y: 0)) == nil)
        #expect(e.blocks.caret(at: CGPoint(x: 200, y: 40), in: e.fragment(at: e.find("```"))) == e.find("graph"))
        #expect(e.blocks.caret(at: CGPoint(x: 200, y: 10), in: e.fragment(at: e.find("$$"))) == e.find("  x"))
        #expect(e.blocks.caret(at: CGPoint(x: 200, y: 10), in: e.fragment(at: e.find("$$y"))) == e.find("y$$"))
        let line = e.fragment(at: e.find("$z")), formula = blockBounds(line)!
        #expect(e.blocks.caret(at: CGPoint(x: formula.midX, y: formula.midY), in: line) == e.find("z$"))
        #expect(e.blocks.caret(at: CGPoint(x: 2, y: 10), in: line) == nil && e.blocks.caret(at: .zero, in: e.fragments[0]) == nil)
        // An open one is ordinary text.
        e.select(e.find("phone"))
        #expect(e.blocks.caret(at: second, in: e.fragment(at: e.find("| phone"))) == nil)
    }

    /// The empty line after a closed block's last line break belongs to that line's fragment.
    @Test func theEmptyLineUnderAGridIsNotTheGrid() {
        let e = Editor("a\n\(table)\n")
        let last = e.fragments.last!
        let row = e.blocks.layout(at: 2)!.rowHeights.last!
        #expect(blockBounds(last)!.height <= row + 0.5)
        #expect(e.blocks.caret(at: CGPoint(x: 20, y: row + 5), in: last) == nil)
        // Nor in the box of an open one: it is as high as with text under it.
        let other = Editor("a\n\(table)\n\nb")
        for e in [e, other] { e.select(e.find("95")) }
        #expect(blockBounds(e.fragment(at: e.find("95")))! == blockBounds(other.fragment(at: other.find("95")))!)
    }

    // MARK: The rest

    @Test func anAgentsMarkMovesToTheVisibleLine() async {
        let e = Editor("a\n\(diagram)\nb\n\n\(table)\nc")
        #expect(await soon { e.isClosed(2) })
        func marked() -> [Int] {
            var out: [Int] = []
            e.storage.enumerateAttribute(.agent, in: e.all) { v, r, _ in if v != nil { out.append((e.text as NSString).lineRange(for: r).location) } }
            return out
        }
        e.agentLines = [3, 8, 10]   // "A --> B", the delimiter row, "phone"
        e.restyleAll()
        #expect(marked() == [e.find("```"), e.find("| Name"), e.find("| phone")])
        e.select(e.find("graph"))
        #expect(marked() == [e.find("  A"), e.find("| Name"), e.find("| phone")])
        e.select(e.find("Name"))
        #expect(marked() == [e.find("```"), e.find("|---"), e.find("| phone")])
    }

    @Test func aClosedBlockHasNoOtherAttributes() {
        let e = Editor("a\n| ![](wm-img://abc) | [x](https://a.b) | `c` |\n|---|---|---|\n| {{date}} | **b** | $5 |\n\nb")
        let range = noteBlocks(e.text)[0].range
        e.storage.enumerateAttributes(in: range) { a, _, _ in
            #expect(a[.link] == nil && a[.backgroundColor] == nil && a[.init("wmImage")] == nil)
        }
        #expect(e.blocks.layout(at: 2)!.texts == [["[image]", "x", "c"], ["{{date}}", "b", "$5"]])
        // Open: fixed-width everywhere, the link stays one, and no picture between the rows.
        e.select(range.location + 1)
        e.storage.enumerateAttributes(in: range) { a, _, _ in
            #expect((a[.font] as? NSFont)?.isFixedPitch == true && a[.init("wmImage")] == nil)
        }
        #expect(e.storage.attribute(.link, at: e.find("x]"), effectiveRange: nil) != nil)
    }

    @Test func cellsShowTheirStyleWithoutTheMarks() throws {
        let e = Editor("a\n| **b** _i_ ~~s~~ | [[Note]] | a \\| b | ![m](wm-audio://a1) `x` | so $x$ **$y$** |\n|---|---|---|---|---|")
        #expect(e.blocks.layout(at: 2)!.texts == [["b i s", "Note", "a | b", "[recording] x", "so $x$ $y$"]])
    }

    @Test func columnsFillTheTextOrScroll() throws {
        let long = String(repeating: "word ", count: 60)
        let text = "| a | \(long)| \(long)|\n|---|---|---|\n| b | c | d |\n\nx"
        let mac = try #require(Editor(text).blocks.layout(at: 0))
        #expect(mac.size.width == 590 && mac.columns[0] < 40 && abs(mac.columns[1] - mac.columns[2]) <= 1)
        let e = Editor(text, width: 340, phone: true)
        let phone = try #require(e.blocks.layout(at: 0))
        #expect(phone.columns[1] == 244 && phone.size.width > 500)
        #expect(e.blocks.wideTables().map(\.range) == [noteBlocks(text)[0].range] && e.blocks.wideTables()[0].layout === phone)
        #expect(blockBounds(e.fragments[0])!.width <= 340)
        e.select(3)
        #expect(e.blocks.wideTables().isEmpty)
        #expect(Editor("\(table)\n\nx", width: 340, phone: true).blocks.wideTables().isEmpty && Editor(text).blocks.wideTables().isEmpty)
    }

    /// A picture too big for the text is made smaller, never larger, and its lines have the room for it.
    @Test func picturesFit() async {
        for (width, height, wanted) in [(1180, 300, CGSize(width: 562, height: 142.9)), (100, 60, CGSize(width: 100, height: 60)),
                                        (100, 8000, CGSize(width: 25, height: 2000))] as [(CGFloat, CGFloat, CGSize)] {
            let e = Editor("\(diagram)\n\nx") { _ in picture(width, height) }
            #expect(await soon { e.isClosed(0) })
            let bounds = blockBounds(e.fragments[0])!
            #expect(bounds.maxY <= e.fragments[0].layoutFragmentFrame.height + 0.5 && abs(bounds.height - wanted.height - 56) < 1)
            // Open, under its source: the same size.
            e.select(0)
            let open = blockBounds(e.fragment(at: e.find("\n```\n") + 1))!
            #expect(abs(open.width - wanted.width) < 1 && abs(open.height - wanted.height) < 1)
        }
    }

    @Test func aBlockIsDrawnUnderItsText() async {
        let e = Editor("a\n\(table)\nb\n\n\(diagram)\n\nso $x$ is\n")
        #expect(await soon { e.isClosed(e.find("$x")) })
        func color(_ image: NSBitmapImageRep, _ x: CGFloat, _ y: CGFloat) -> String {
            let c = image.colorAt(x: Int(x), y: Int(y))!   // as the bytes are: already sRGB
            return String(format: "%02x%02x%02x", Int((c.redComponent * 255).rounded()), Int((c.greenComponent * 255).rounded()), Int((c.blueComponent * 255).rounded()))
        }
        var image = e.drawn()
        let header = e.fragment(at: 2).layoutFragmentFrame
        #expect(color(image, 300, header.minY + 5) == "ecebe7")
        #expect(color(image, 300, header.maxY + 5) == "ffffff")
        #expect(reds(image, below: 0) > 40 * 20 + 30 * 15)   // the diagram and the formula
        // Open: the box, the caret's row, and the text still over both.
        e.select(e.find("laptop"))
        image = e.drawn()
        let first = e.fragment(at: 2).layoutFragmentFrame, row = e.fragment(at: e.find("| laptop")).layoutFragmentFrame
        #expect(color(image, 500, first.midY + 5) == "f4f3f0" && color(image, 500, row.midY + 5) == "dde8fb")
        let dark = (Int(row.minX)..<100).filter { x in (Int(row.minY)..<Int(row.maxY)).contains { image.colorAt(x: x, y: $0)!.brightnessComponent < 0.5 } }
        #expect(dark.count > 20)
    }

    /// In a real text view, which is in no window: opening and closing leave the selection where it is, and
    /// an open table takes the letters of an input method while they are still being put together.
    @Test func aTextViewKeepsItsSelectionAndWhatIsComposed() {
        let tv = NSTextView(usingTextLayoutManager: true)
        tv.frame = CGRect(x: 0, y: 0, width: 600, height: 400)
        tv.string = "a\n\(table)\n\nb and c"
        let storage = tv.textStorage!
        let blocks = EditorBlocks(renderer: Renderer { _ in picture() }, look: Editor.look()) { _ in }
        func restyle(_ ranges: [NSRange]) {
            storage.beginEditing()
            for r in ranges {
                storage.setAttributes([.font: Editor.body, .foregroundColor: NSColor.labelColor, .paragraphStyle: Editor.paragraph], range: r)
                blocks.style(storage, in: r)
            }
            storage.endEditing()
        }
        func select(_ location: Int, _ length: Int = 0) {
            let r = NSRange(location: location, length: length)
            tv.setSelectedRange(r)
            restyle(blocks.select(r, in: tv.string))
            #expect(tv.selectedRange() == r)
        }
        func find(_ s: String) -> Int { (tv.string as NSString).range(of: s).location }
        _ = blocks.textChanged(tv.string, byUser: false)
        restyle([NSRange(location: 0, length: storage.length)])
        select(find("b and"), 3)
        select(find("laptop") + 6)      // opens
        #expect(blocks.openTable != nil)
        // Telex: "đ" from "d", "dd".
        for letters in ["d", "đ", "đo", "đỏ"] {
            tv.setMarkedText(letters, selectedRange: NSRange(location: letters.utf16.count, length: 0), replacementRange: NSRange(location: NSNotFound, length: 0))
            let marked = tv.markedRange(), selected = tv.selectedRange()
            #expect(marked.length == letters.utf16.count)
            restyle(blocks.select(selected, in: tv.string) + blocks.textChanged(tv.string, byUser: true) + [(tv.string as NSString).paragraphRange(for: marked)])
            #expect(tv.markedRange() == marked && tv.selectedRange() == selected)
        }
        tv.insertText("đỏ", replacementRange: NSRange(location: NSNotFound, length: 0))
        restyle(blocks.textChanged(tv.string, byUser: true))
        #expect(tv.string.contains("| laptopđỏ | 40 ms |") && !tv.hasMarkedText())
        select(0)                       // closes
        #expect(blocks.openTable == nil && storage.attribute(.foregroundColor, at: 2, effectiveRange: nil) as? NSColor == .clear)
        select(0, storage.length)
    }

    // MARK: Speed

    @Test func anUnchangedTableIsMeasuredOnce() {
        let e = Editor("a\n\(table)\n\nb\n| p | q |\n|---|---|\n| 1 | 2 |\n\nc")
        #expect(e.blocks.measured == 2)
        e.restyleAll()
        for at in [3, 0, e.find("| p"), 0] { e.select(at) }
        for _ in 0..<3 { e.type("x", at: e.storage.length) }
        e.type("x", at: 0)
        #expect(e.blocks.measured == 2)
        e.type("x", at: e.end("laptop"))
        #expect(e.blocks.measured == 2)   // open: not measured while you type
        e.select(0)
        #expect(e.blocks.measured == 3)
    }

    @Test func textChangedIsFastInALongNote() {
        let rows = "| a | b |\n|---|--:|\n" + String(repeating: "| 1 | đo 🙂 |\n", count: 8)
        let prose = String(repeating: "Some **bold** text with a | pipe and $x$.\n- [ ] a task\n> a quote\n\n", count: 22) + "## Heading\n\n"
        let text = String(repeating: rows + "\n" + prose, count: 100)
        #expect(text.components(separatedBy: "\n").count > 10_000)
        let e = Editor(text)
        for (name, at) in [("in the text", e.find("text")), ("in a table", e.find("đo"))] {
            e.select(at)
            var changed: [Duration] = [], selected: [Duration] = [], styled: [Duration] = []
            for i in 0..<5 {
                e.storage.replaceCharacters(in: NSRange(location: at + i, length: 0), with: "x")
                let new = e.text, clock = ContinuousClock()
                var ranges: [NSRange] = []
                changed.append(clock.measure { ranges = e.blocks.textChanged(new, byUser: true) })
                selected.append(clock.measure { ranges += e.blocks.select(NSRange(location: at + i + 1, length: 0), in: new) })
                styled.append(clock.measure { e.blocks.style(e.storage, in: (new as NSString).paragraphRange(for: NSRange(location: at, length: 1))) })
                #expect(ranges.reduce(0) { $0 + $1.length } < 400)
            }
            print("typing \(name) of 10,000 lines: textChanged \(changed.min()!), select \(selected.min()!), style \(styled.min()!)")
            #expect(changed.min()! < .seconds(1))   // the target is 50 ms; the limit is this high so a busy Mac doesn't fail it
        }
    }
}

/// How many pixels under `y` are red.
private func reds(_ image: NSBitmapImageRep, below y: CGFloat) -> Int {
    var n = 0
    for y in max(0, Int(y))..<image.pixelsHigh {
        for x in 0..<image.pixelsWide {
            let c = image.colorAt(x: x, y: y)!
            if c.redComponent > 0.75, c.greenComponent < 0.55, c.blueComponent < 0.55 { n += 1 }
        }
    }
    return n
}
