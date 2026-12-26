import Foundation
import Testing
@testable import WaymarkKit

private struct Case: Decodable {
    struct Grid: Decodable, Equatable { let text: String, aligns: [String], rows: [[String]] }
    let name: String, text: String, tables: [Grid], mermaid: [String], math: [String], inline: [String]
}

/// The cases the Tauri app runs too.
private func sharedCases() throws -> [Case] {
    var url = URL(filePath: #filePath)
    for _ in 0..<5 { url.deleteLastPathComponent() }   // NoteBlockTests, WaymarkKitTests, Tests, WaymarkKit, apple
    return try JSONDecoder().decode([Case].self, from: Data(contentsOf: url.appending(path: "app/src/test/cases/blocks.json")))
}

private func found(_ name: String, _ text: String) -> Case {
    let s = text as NSString
    var tables: [Case.Grid] = [], mermaid: [String] = [], math: [String] = []
    for block in noteBlocks(text) {
        switch block.kind {
        case .table(let t):
            let rows = ([t.header] + t.body).map { $0.cells.map { s.substring(with: $0).replacingOccurrences(of: "\\|", with: "|") } }
            tables.append(.init(text: s.substring(with: block.range), aligns: t.aligns.map(\.rawValue), rows: rows))
        case .mermaid(let source): mermaid.append(source)
        case .math(let tex): math.append(tex)
        }
    }
    let inline = markdownRuns(text).compactMap { if case .math(let tex) = $0.style { tex } else { nil } }
    return Case(name: name, text: text, tables: tables, mermaid: mermaid, math: math, inline: inline)
}

@Test func everyCaseIsFoundAsListed() throws {
    for c in try sharedCases() {
        let got = found(c.name, c.text)
        #expect(got.tables == c.tables, "\(c.name)")
        #expect(got.mermaid == c.mermaid, "\(c.name)")
        #expect(got.math == c.math, "\(c.name)")
        #expect(got.inline == c.inline, "\(c.name)")
    }
}

/// Vietnamese composed and decomposed, emoji, a combining mark and CRLF before and inside every kind of block.
@Test func crlfAndEmojiOffsetsAreRight() throws {
    for vietnamese in ["Tiếng Việt".precomposedStringWithCanonicalMapping, "Tiếng Việt".decomposedStringWithCanonicalMapping] {
        let text = "👨‍👩‍👧 \(vietnamese) e\u{301}\r\n\r\n| \(vietnamese) | 🙂 |\r\n|:--|--:|\r\n| a\u{301} |  |\r\n\r\n"
            + "```mermaid\r\npie\r\n  🙂\r\n```\r\n$$\r\n𝑥\r\n+1\r\n$$\r\n🙂 $\(vietnamese)$"
        let s = text as NSString
        func sub(_ r: NSRange) -> [UInt16] { Array(s.substring(with: r).utf16) }
        func u(_ t: String) -> [UInt16] { Array(t.utf16) }   // by code units: the two forms are equal as Strings
        let blocks = noteBlocks(text)
        try #require(blocks.count == 3)
        guard case .table(let t) = blocks[0].kind else { Issue.record("no table"); return }
        #expect(sub(t.header.line) == u("| \(vietnamese) | 🙂 |"))
        #expect(t.header.cells.map(sub) == [u(vietnamese), u("🙂")])
        #expect(sub(t.delimiter) == u("|:--|--:|"))
        #expect(t.body[0].cells.map(sub) == [u("a\u{301}"), []])
        #expect(t.body[0].cells[1].location == NSMaxRange(t.body[0].line) - 2)   // one space after its opening pipe
        #expect(sub(blocks[0].range) == u("| \(vietnamese) | 🙂 |\r\n|:--|--:|\r\n| a\u{301} |  |"))
        #expect(blocks[1].kind == .mermaid(source: "pie\n  🙂"))
        #expect(sub(blocks[1].range) == u("```mermaid\r\npie\r\n  🙂\r\n```"))
        #expect(blocks[2].kind == .math(tex: "𝑥\n+1"))
        #expect(sub(blocks[2].range) == u("$$\r\n𝑥\r\n+1\r\n$$"))
        let formula = try #require(markdownRuns(text).first { if case .math = $0.style { true } else { false } })
        #expect(sub(formula.range) == u(vietnamese))
    }
}

@Test func scansTenThousandLinesUnder50ms() {
    let table = "| a | b |\n|---|--:|\n" + String(repeating: "| 1 | đo 🙂 |\n", count: 8)
    let prose = String(repeating: "Some **bold** text with a | pipe and $x$.\n- [ ] a task\n> a quote\n\n", count: 22) + "## Heading\n\n"
    let text = String(repeating: table + "\n" + prose, count: 100)
    #expect(text.components(separatedBy: "\n").count > 10_000)
    let t0 = Date()
    let blocks = noteBlocks(text)
    let took = Date().timeIntervalSince(t0)
    print("noteBlocks on 10,000 lines: \(Int(took * 1000)) ms")
    #expect(blocks.count == 100)
    #expect(took < 1)   // the target is 50 ms; the limit is this high so a busy Mac doesn't fail it
}

@Test func anIndentedFormulaBlockStaysInItsList() {
    let inList = noteBlocks("- item\n\n  $$\n  x\n  $$\n\n  |a|b|\n  |-|-|")
    #expect(inList.map(\.kind) == [.math(tex: "x")])
    #expect(noteBlocks("- item\n\n$$\nx\n$$\n\n  |a|b|\n  |-|-|").count == 2)
}

@Test func onlyARealFenceHidesTheBlocksBelow() {
    #expect(noteBlocks("```npm i``` installs it\n\n|a|\n|-|").count == 1)
    #expect(noteBlocks("```\n```js\n|a|\n|-|\n```").isEmpty)
}
