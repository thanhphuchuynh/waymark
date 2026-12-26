import Foundation
import Testing
@testable import WaymarkKit

private struct Case: Decodable {
    struct Edit: Decodable, Equatable { let from: UInt32, to: UInt32, insert: String }
    let name: String, action: String, before: String, after: String?
    /// The edits that go to the core, where they matter for a merge.
    let sends: [Edit]?
}

/// The cases the Tauri app runs too.
private func sharedCases() throws -> [Case] {
    var url = URL(filePath: #filePath)
    for _ in 0..<5 { url.deleteLastPathComponent() }
    return try JSONDecoder().decode([Case].self, from: Data(contentsOf: url.appending(path: "app/src/test/cases/table-commands.json")))
}

/// A table as its texts: the header and the body rows.
private struct Grid: Equatable {
    var rows: [[String]], aligns: [Table.Align]
    var columns: Int { aligns.count }
    /// Short rows filled up, so that a row with missing cells reads as one with empty ones.
    var filled: [[String]] { rows.map { $0 + Array(repeating: "", count: max(0, columns - $0.count)) } }
}

private func grids(_ text: String) -> [Grid] {
    let s = text as NSString
    return noteBlocks(text).compactMap {
        guard case .table(let t) = $0.kind else { return nil }
        return Grid(rows: ([t.header] + t.body).map { $0.cells.map { s.substring(with: $0) } }, aligns: t.aligns)
    }
}

/// After any command the table is still there and no cell it didn't touch has changed.
private func checkKept(_ before: String, _ after: String, _ action: TableAction, _ note: String) {
    let b = grids(before), a = grids(after)
    let note = Comment(rawValue: "\(note)\n\(before.debugDescription)\n\(after.debugDescription)")
    if action == .insertTable {
        var rest = a
        for g in b { if let i = rest.firstIndex(of: g) { rest.remove(at: i) } }
        #expect(rest.count == 1 && a.count == b.count + 1, note)
        return
    }
    guard a.count == b.count, let i = b.indices.first(where: { b[$0] != a[$0] }) else {
        #expect(a == b, note)
        return
    }
    let old = b[i], new = a[i]
    /// `long` is `short` with one element more, somewhere.
    func oneMore<T: Equatable>(_ short: [T], _ long: [T]) -> Bool {
        long.count == short.count + 1 && long.indices.contains { var l = long; l.remove(at: $0); return l == short }
    }
    switch action {
    case .nextCell, .previousCell, .newRow, .rowAbove, .rowBelow:
        #expect(new.aligns == old.aligns, note)
        let added = new.rows.count == old.rows.count + 1, gone = new.rows.count == old.rows.count - 1
        if added { #expect(oneMore(old.filled, new.filled) || oneMore(old.rows, new.rows), note) }
        else if gone { #expect(action == .newRow && Array(old.rows.dropLast()) == new.rows && old.rows.last!.allSatisfy(\.isEmpty), note) }
        else { #expect(new.filled == old.filled, note) }
    case .deleteRow:
        #expect(new.aligns == old.aligns && oneMore(new.rows, old.rows), note)
    case .lineUp:
        #expect(new.aligns == old.aligns && new.rows == old.filled, note)
    case .alignLeft, .alignCenter, .alignRight:
        #expect(new.rows == old.rows && zip(old.aligns, new.aligns).filter { $0 != $1 }.count == 1, note)
    case .columnLeft, .columnRight:
        #expect(new.rows.count == old.rows.count && (0...old.columns).contains { c in
            var aligns = old.aligns; aligns.insert(.none, at: c)
            return new.aligns == aligns && zip(old.rows, new.rows).allSatisfy { o, n in
                var with = o
                while with.count < c { with.append("") }
                with.insert("", at: c)
                return n == with || n == o   // a row too short for the new cell stays as it is
            }
        }, note)
    case .deleteColumn:
        #expect(new.rows.count == old.rows.count && (0..<old.columns).contains { c in
            var aligns = old.aligns; aligns.remove(at: c)
            return new.aligns == aligns && zip(old.rows, new.rows).allSatisfy { o, n in
                var without = o
                if c < without.count { without.remove(at: c) }
                return n == without || (without.isEmpty && n == [""])
            }
        }, note)
    case .insertTable: break
    }
}

private func marked(_ text: String) -> (String, Int) {
    let s = text as NSString, at = s.range(of: "‸").location
    return (s.replacingCharacters(in: NSRange(location: at, length: 1), with: ""), at)
}

private func shown(_ text: String, _ selection: NSRange) -> String {
    (text as NSString).replacingCharacters(in: NSRange(location: selection.location, length: 0), with: "‸")
}

@Test func everyCommandCaseGivesItsResult() throws {
    let cases = try sharedCases()
    #expect(Set(cases.map(\.action)) == Set(TableAction.allCases.map(\.rawValue)))
    for c in cases {
        let action = try #require(TableAction(rawValue: c.action))
        let (text, at) = marked(c.before)
        let result = tableCommand(text, selection: NSRange(location: at, length: 0), action)
        let got = result.map { shown(apply(text, $0), $0.selection) }
        #expect(got == c.after, "\(c.name)")
        if let result { checkKept(text, apply(text, result), action, c.name) }
        if let result, let sends = c.sends {
            #expect(smallEdits(from: text, to: apply(text, result)).map { Case.Edit(from: $0.from, to: $0.to, insert: $0.insert) } == sends, "\(c.name)")
        }
    }
}

@Test func commandsKeepGeneratedTables() {
    var random = Seeded(state: 42)
    let cells = ["", "", "\u{301}", "\u{E31}a", "a", "bee", "日本", "🙂", "x \\| y", "`c \\| d`", "- y", "# h", "> q", "```", "a\\", "**b**", "1. x", "---", ":-:"]
    var tables = 0
    for round in 0..<600 {
        let eol = round % 3 == 0 ? "\r\n" : "\n"
        let columns = Int.random(in: 1...4, using: &random)
        let outer = Bool.random(using: &random)
        func row(_ n: Int, _ pool: [String]) -> String {
            let joined = (0..<n).map { _ in pool.randomElement(using: &random)! }.joined(separator: " | ")
            return outer || n < 2 ? "| \(joined) |" : joined
        }
        var lines = [row(columns, cells), row(columns, ["---", ":--", ":-:", "--:", "-"])]
        for _ in 0..<Int.random(in: 0...4, using: &random) { lines.append(row(max(1, columns + Int.random(in: -2...2, using: &random)), cells)
                + ["", "", " "].randomElement(using: &random)!)
        }
        let head = ["", "text\n\n", "# t\n"].randomElement(using: &random)!
        let tail = ["", "\n", "\n\nafter", "\n# h"].randomElement(using: &random)!
        // Literal: a line break with a combining mark after it isn't found otherwise.
        let text = (head + lines.joined(separator: "\n") + tail).replacingOccurrences(of: "\n", with: eol, options: .literal)
        guard grids(text).count == 1, let block = noteBlocks(text).first else { continue }
        tables += 1
        for action in TableAction.allCases {
            var at = block.range.location + Int.random(in: 0...block.range.length, using: &random)
            // Never inside a CRLF or a surrogate pair.
            at = at < (text as NSString).length ? (text as NSString).rangeOfComposedCharacterSequence(at: at).location : at
            guard let c = tableCommand(text, selection: NSRange(location: at, length: 0), action) else { continue }
            let after = apply(text, c)
            checkKept(text, after, action, "\(action) at \(at)")
            #expect(c.selection.location <= (after as NSString).length)
            if eol == "\r\n" { #expect(!after.replacingOccurrences(of: "\r\n", with: "", options: .literal).utf16.contains(10)) }
            if action == .lineUp {
                #expect(lineUp(after, tableAt: c.selection.location, keeping: c.selection) == nil,
                        "lines up twice: \(after.debugDescription)")
            }
        }
    }
    #expect(tables > 300)
}

private struct Seeded: RandomNumberGenerator {
    var state: UInt64
    mutating func next() -> UInt64 {   // SplitMix64
        state &+= 0x9E3779B97F4A7C15
        var z = state
        z = (z ^ (z >> 30)) &* 0xBF58476D1CE4E5B9
        z = (z ^ (z >> 27)) &* 0x94D049BB133111EB
        return z ^ (z >> 31)
    }
}

@Test func lineUpMovesASelectionAlong() throws {
    let text = "x\n|a|b|\n|-|-|\n|cc|d|\n\ntail"
    let s = text as NSString
    let from = s.range(of: "cc").location, to = s.range(of: "tail").location + 2
    let c = try #require(lineUp(text, tableAt: from, keeping: NSRange(location: from, length: to - from)))
    let after = apply(text, c) as NSString
    #expect(after.substring(with: c.selection).hasPrefix("cc "))
    #expect(after.substring(with: c.selection).hasSuffix("|\n\nta"))
    let before = try #require(lineUp(text, tableAt: from, keeping: NSRange(location: 1, length: 0)))
    #expect(before.selection == NSRange(location: 1, length: 0))
}

@Test func theMenuIsForOneRow() throws {
    let first = "| a | b |\n|---|---|\n| r1 | 1 |\n| r2 | 2 |\n| r3 | 3 |", text = "\(first)\n\nwords\n\n| c | d |\n|---|---|\n| x | y |", s = text as NSString
    func at(_ word: String) -> Int { s.range(of: word).location }
    func menu(_ from: Int, _ to: Int, click: String) -> Set<TableAction>? { tableActions(text, selection: NSRange(location: from, length: to - from), click: at(click)) }
    // All of the note, on the second table; and rows 1 to 3, on the third.
    #expect(menu(0, s.length, click: "x |") == nil && menu(0, s.length, click: "a |") == nil)
    #expect(menu(at("r1"), at("3 |") + 1, click: "r3") == nil && menu(at("r1"), at("3 |") + 1, click: "r1") == nil)
    #expect(menu(at("r2"), at("r2"), click: "r3") == nil && menu(at("words"), at("words"), click: "words") == nil)
    // One row, from its first character to its line break.
    let row = s.lineRange(for: NSRange(location: at("r2"), length: 0))
    for (from, to) in [(row.location, row.location), (at("r2"), at("2 |") + 1), (row.location, NSMaxRange(row) - 1), (row.location, NSMaxRange(row))] {
        #expect(menu(from, to, click: "r2")?.contains(.deleteRow) == true)
    }
    #expect(menu(row.location, NSMaxRange(row) + 1, click: "r2") == nil)
}

/// They would act on the first of the cells, wherever the click was.
@Test func severalCellsOfARowOfferNoColumnItems() {
    let row = "| laptop | 40 | good |"
    let columns: Set<TableAction> = [.columnLeft, .columnRight, .alignLeft, .alignCenter, .alignRight, .deleteColumn]
    for eol in ["\n", "\r\n"] {
        let text = ["| Name | Speed | Note |", "|---|--:|---|", row, "| phone | 95 | slow |"].joined(separator: eol), s = text as NSString
        func menu(_ selected: String) -> Set<TableAction>? { tableActions(text, selection: s.range(of: selected), click: s.range(of: "good").location) }
        // The whole row, with its line break as after a triple click, and parts of it.
        for selected in [row, row + eol, "laptop | 40 | good", "laptop | 40", "40 | good |"] {
            #expect(menu(selected) == [.rowAbove, .rowBelow, .deleteRow, .lineUp], "\(selected)")
        }
        // In one cell they stay, also with its pipe in front, and with the one pipe or space a right-click selects.
        for selected in ["laptop", "| laptop", " good ", "good"] { #expect(menu(selected)?.isSuperset(of: columns) == true, "\(selected)") }
        for at in 0..<(row as NSString).length {
            let selection = NSRange(location: s.range(of: row).location + at, length: 1)
            #expect(tableActions(text, selection: selection, click: selection.location)?.isSuperset(of: columns) == true, "\(at)")
        }
    }
}

/// It reads the note once for all of them: each has to be what the command itself would say.
@Test func theMenuKnowsWhatEachCommandCanDo() {
    let actions = Set(TableAction.allCases).subtracting([.nextCell, .previousCell, .newRow, .insertTable])
    for text in ["| a | b |\n|---|--:|\n| 1 | 2 | 3 |\n| 4 |\n\nx", "| a |\n|---|\n| 1 |", "| a   | b   |\r\n| --- | --- |\r\n| 1   | 2   |\r\n", "a|b\n-|-\n", "x\n\n| a\u{2028} | b |\n|---|---|"] {
        let s = text as NSString
        for at in 0...s.length where at == 0 || s.character(at: at - 1) != 13 {   // not inside a CRLF
            let selection = NSRange(location: at, length: 0)
            #expect(tableActions(text, selection: selection, click: at) ?? [] == actions.filter { tableCommand(text, selection: selection, $0) != nil }, "\(text) \(at)")
        }
    }
}

@Test func displayWidthCountsCJKAndEmojiAsTwo() {
    #expect(displayWidth("abc") == 3)
    #expect(displayWidth("日本") == 4)
    #expect(displayWidth("Ａ") == 2)
    #expect(displayWidth("한") == 2)
    #expect(displayWidth("e\u{301}") == 1)
    #expect(displayWidth("👨‍👩‍👧") == 2)
    #expect(displayWidth("🇻🇳") == 2)
    #expect(displayWidth("❤️") == 2)
    #expect(displayWidth("❤") == 1)
    #expect(displayWidth("Đ") == 1)
}

@Test func crlfStaysCrlf() throws {
    let text = "| a | b |\r\n|---|---|\r\n| 1 | 2 |"
    for action in TableAction.allCases where action != .deleteRow {
        for at in [(text as NSString).length - 2, 2] {
            guard let c = tableCommand(text, selection: NSRange(location: at, length: 0), action) else { continue }
            #expect(!apply(text, c).replacingOccurrences(of: "\r\n", with: "").contains("\n"), "\(action)")
        }
    }
}
