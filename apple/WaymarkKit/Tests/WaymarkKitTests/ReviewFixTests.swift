import Foundation
import Testing
@testable import WaymarkKit

/// Plays the editor: takes a proposed reload only if it still shows the text it was based on.
@MainActor
func settle(_ b: Browser, _ editor: inout String) async throws {
    for _ in 0..<50 where b.pendingReload == nil { try await Task.sleep(for: .milliseconds(20)) }
    guard let r = b.pendingReload else { return }
    if editor == r.from, b.acceptReload(r) { editor = r.text } else { b.declineReload(r) }
}

@MainActor @Test func agentEditWhileTypingKeepsBoth() async throws {
    let lib = await openLibrary()
    let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    var editor = "hello\nx"
    await b.edit(text: editor)
    // An agent writes while the user is mid-word.
    _ = try await lib.run { try $0.applyEdit(id: id, edits: [TextEdit(from: 0, to: 0, insert: "AGENT ")], baseVersion: nil) }
    lib.listener.noteChanged(id: id, source: .agent)
    try await Task.sleep(for: .milliseconds(50))
    editor += "y"
    await b.edit(text: editor)
    // A keystroke lands before the editor takes the reload: it must decline, not clobber.
    editor += "Q"
    try await settle(b, &editor)
    #expect(editor == "hello\nxyQ")
    await b.edit(text: editor)
    try await settle(b, &editor)
    #expect(editor == "AGENT hello\nxyQ")
    editor += "z"
    await b.edit(text: editor)
    #expect(try await body(lib, id) == "AGENT hello\nxyQz")
}

@MainActor @Test func titleGoesToTheNoteItWasTypedFor() async throws {
    let lib = await openLibrary()
    let b = Browser(library: lib)
    await b.createNote()
    let a = try #require(b.selectedNoteId)
    await b.createNote()
    await b.setTitle("for A", for: a)
    #expect(try await lib.run { try $0.note(id: a).meta.title } == "for A")
    #expect(b.openNote?.meta.title != "for A")
}

@MainActor @Test func anotherWindowSeesEdits() async throws {
    let lib = await openLibrary()
    let one = Browser(library: lib), two = Browser(library: lib)
    await one.createNote()
    let id = try #require(one.selectedNoteId)
    await two.selectNote(id)
    var shown = ""
    await one.edit(text: "typed in window one")
    try await settle(two, &shown)
    #expect(shown == "typed in window one")
}

@MainActor @Test func syncChangeReloadsTheOpenNote() async throws {
    let lib = await openLibrary()
    let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    _ = try await lib.run { try $0.applyEdit(id: id, edits: [TextEdit(from: 0, to: 0, insert: "from my other Mac")], baseVersion: nil) }
    lib.listener.notesChanged()
    var shown = ""
    try await settle(b, &shown)
    #expect(shown == "from my other Mac")
}

@MainActor @Test func quittingSavesQueuedTyping() async throws {
    let lib = await openLibrary()
    let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    b.type(text: "one", in: id)
    b.type(text: "one two", in: id)
    b.queueTitle("Last word", for: id)
    await lib.drain()
    #expect(try await body(lib, id) == "one two")
    #expect(try await lib.run { try $0.note(id: id).meta.title } == "Last word")
}

@MainActor @Test func notebookSearchIsNotCutOffByOtherMatches() async throws {
    let lib = await openLibrary()
    let b = Browser(library: lib)
    await lib.createNotebook(name: "Work", parent: nil)
    let work = try #require(lib.notebooks.first?.id)
    _ = try await lib.run { s in
        let n = try s.createNote(notebookId: work)
        _ = try s.setTitle(id: n.id, title: "plan")
        _ = try s.applyEdit(id: n.id, edits: [TextEdit(from: 0, to: 0, insert: "a long note that mentions sync once among many other words " + String(repeating: "filler ", count: 200))], baseVersion: nil)
        for i in 0..<250 {
            let m = try s.createNote(notebookId: nil)
            _ = try s.setTitle(id: m.id, title: "sync \(i)")
            _ = try s.applyEdit(id: m.id, edits: [TextEdit(from: 0, to: 0, insert: "sync sync sync")], baseVersion: nil)
        }
    }
    await lib.refresh()
    await b.select(.notebook(work))
    await b.setQuery("sync")
    #expect(b.visibleNotes.map(\.meta.title) == ["plan"])
}

private let loose = "| Item | Who |\n|---|---|\n| apples and pears | Ana |\n| tea | Bo |"
private let cellTexts = ["Item", "Who", "apples and pears", "Ana", "tea", "Bo"]

private func linedUp(_ text: String) throws -> String {
    let c = try #require(lineUp(text, tableAt: 0, keeping: NSRange(location: 0, length: 0)))
    return apply(text, c)
}

private func count(_ part: String, in text: String) -> Int { text.components(separatedBy: part).count - 1 }

/// Two devices save their own change to `old` without having seen the other's: what the core makes of
/// it, in both orders, a few times each because it picks at random whose text comes first.
@MainActor
private func merges(_ old: String, _ one: String, _ two: String) async throws -> Set<String> {
    let lib = await openLibrary()
    let b = Browser(library: lib)
    var out: Set<String> = []
    for round in 0..<8 {
        await b.createNote()
        let id = try #require(b.selectedNoteId)
        await b.edit(text: old)
        let base = try await lib.run { try $0.note(id: id).version }
        for new in round % 2 == 0 ? [one, two] : [two, one] {
            let edits = smallEdits(from: old, to: new)
            _ = try await lib.run { try $0.applyEdit(id: id, edits: edits, baseVersion: base) }
        }
        out.insert(try await body(lib, id))
    }
    return out
}

private func expectOneTable(_ text: String, columns: Int, rows: Int) {
    let tables = noteBlocks(text).compactMap { if case .table(let t) = $0.kind { t } else { nil } }
    #expect(tables.count == 1 && tables.first?.aligns.count == columns && tables.first?.body.count == rows,
            "not a \(columns) x \(rows) table:\n\(text)")
}

@MainActor @Test(arguments: [
    loose,
    loose.replacingOccurrences(of: "|---|---|", with: "|:--|--:|"),
    // Only the delimiter row changes.
    "| Item | Who |\n|---|---|\n| teas | Ana |\n| cake | Bob |",
])
func twoDevicesLineUpTheSameTable(_ table: String) async throws {
    let lined = try linedUp(table)
    for merged in try await merges(table, lined, lined) {
        expectOneTable(merged, columns: 2, rows: 2)
        for cell in cellTexts where table.contains(cell) { #expect(count(cell, in: merged) == 1, "\(cell): \(merged)") }
    }
}

/// A wide column takes new dashes, wherever it is and whatever the row starts from.
@MainActor @Test(arguments: [
    ("|---|---|", 1), ("|---|---|---|", 1), ("|---|---|---|", 2), ("|----|----|", 1), ("|:--|--:|", 1),
    ("|:---|---:|", 1), ("|---:|---:|", 1), ("| --- | --- |", 1), ("|:-:|:-:|", 1),
])
func twoDevicesLineUpAWideColumn(_ delimiter: String, _ wide: Int) async throws {
    let columns = delimiter.split(separator: "|").count
    func row(_ cells: [String]) -> String { "| " + cells.joined(separator: " | ") + " |" }
    let names = Array(["a", "b", "c"].prefix(columns))
    var cells = names.map { $0 + "1" }
    cells[wide] = "a much wider cell"
    let table = [row(names), delimiter, row(cells)].joined(separator: "\n")
    let lined = try linedUp(table)
    for merged in try await merges(table, lined, lined) {
        expectOneTable(merged, columns: columns, rows: 1)
        for cell in cells { #expect(count(cell, in: merged) == 1, "\(cell): \(merged)") }
    }
}

private struct SeededTables: RandomNumberGenerator {
    var state: UInt64
    mutating func next() -> UInt64 {   // SplitMix64
        state &+= 0x9E3779B97F4A7C15
        var z = state
        z = (z ^ (z >> 30)) &* 0xBF58476D1CE4E5B9
        z = (z ^ (z >> 27)) &* 0x94D049BB133111EB
        return z ^ (z >> 31)
    }
}

/// The text of every cell, header first. Empty when `text` isn't one table.
private func tableRows(_ text: String) -> [[String]] {
    let tables = noteBlocks(text).compactMap { if case .table(let t) = $0.kind { t } else { nil } }
    guard tables.count == 1, let t = tables.first else { return [] }
    return ([t.header] + t.body).map { $0.cells.map((text as NSString).substring(with:)) }
}

/// Tables as people and agents write them: dashes of any number, often as wide as the header, so that
/// lining up gives one column more of them and another fewer.
@MainActor @Test func twoDevicesLineUpAnyTable() async throws {
    var random = SeededTables(state: 7)
    let lib = await openLibrary()
    let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    var broken: [String] = [], inCore = 0
    for n in 0..<2000 {
        let columns = Int.random(in: 1...4, using: &random)
        let spaced = Bool.random(using: &random)
        func row(_ cells: [String]) -> String {
            spaced ? "| " + cells.joined(separator: " | ") + " |" : "|" + cells.joined(separator: "|") + "|"
        }
        let rows = (0..<3).map { r in
            (0..<columns).map { c in String(repeating: Character(UnicodeScalar(UInt8(97 + r * 4 + c))), count: Int.random(in: 1...14, using: &random)) }
        }
        let delimiter = (0..<columns).map { _ in
            let colons = Int.random(in: 0...3, using: &random)
            return (colons & 1 == 1 ? ":" : "") + String(repeating: "-", count: Int.random(in: 2...14, using: &random)) + (colons & 2 == 2 ? ":" : "")
        }
        let table = ([row(rows[0]), row(delimiter)] + rows.dropFirst().map(row)).joined(separator: "\n")
        guard let c = lineUp(table, tableAt: 0, keeping: NSRange(location: 0, length: 0)) else { continue }
        let edits = smallEdits(from: table, to: apply(table, c))
        // Both send the same edits, so what they take out goes once and what they put in stands twice.
        let merged = NSMutableString(string: table)
        for e in edits.reversed() {
            merged.replaceCharacters(in: NSRange(location: Int(e.from), length: Int(e.to - e.from)), with: e.insert + e.insert)
        }
        if tableRows(merged as String) != rows { broken.append("\(table)\n->\n\(merged)") }
        // The core agrees, on a few hundred of them.
        guard n % 8 == 0 else { continue }
        inCore += 1
        let real = try await lib.run { session in
            let old = try session.note(id: id).body
            _ = try session.applyEdit(id: id, edits: [TextEdit(from: 0, to: UInt32(old.utf16.count), insert: table)], baseVersion: nil)
            let base = try session.note(id: id).version
            for _ in 0..<2 { _ = try session.applyEdit(id: id, edits: edits, baseVersion: base) }
            return try session.note(id: id).body
        }
        if tableRows(real) != rows { broken.append("core: \(table)\n->\n\(real)") }
    }
    #expect(broken.isEmpty, "\(broken.count) broken, the first:\n\(broken.first ?? "")")
    #expect(inCore > 200)
}

/// One row can be all there is to line up.
@MainActor @Test func twoDevicesLineUpOneNewRow() async throws {
    let table = "| Item | Who | N   |\n| ---- | --- | --- |\n| tea | Bo | 4 |"
    for merged in try await merges(table, try linedUp(table), try linedUp(table)) {
        #expect(tableRows(merged) == [["Item", "Who", "N"], ["tea", "Bo", "4"]], "\(merged)")
    }
}

@MainActor @Test(arguments: ["|---|---|", "|:--|--:|"])
func oneDeviceLinesUpWhileTheOtherAddsAColumn(_ delimiter: String) async throws {
    let table = loose.replacingOccurrences(of: "|---|---|", with: delimiter)
    let c = try #require(tableCommand(table, selection: NSRange(location: (table as NSString).range(of: "Who").location, length: 0),
                                      .columnRight))
    for merged in try await merges(table, try linedUp(table), apply(table, c)) {
        expectOneTable(merged, columns: 3, rows: 2)
        for cell in cellTexts { #expect(count(cell, in: merged) == 1, "\(cell): \(merged)") }
    }
}

private let days = [["Day", "Sum", "What"], ["2026-12-23", "40", "tea"], ["2026-12-24", "100", "milk"], ["2026-12-25", "5", "rice"], ["2026-12-26", "7", "salt"]]
private func table(_ rows: [[String]]) -> String {
    let lines = rows.map { "| " + $0.joined(separator: " | ") + " |" }
    return ([lines[0], "| --- | --- | --- |"] + lines.dropFirst()).joined(separator: "\n") + "\n\nafter"
}

/// One device deletes the row of 2026-12-24, the other changes that row or one beside it, or also leaves the table.
/// What it wrote in the deleted row may be left at the end of the row above, never in the figures of the next.
@MainActor @Test(arguments: [("100", "1000"), ("milk", "oat milk"), ("40", "400"), (" 5 ", " 55 "), ("tea", "a longer tea")], [false, true])
func aRowDeletedWhileTheOtherDeviceTypesInTheTable(_ change: (String, String), _ linesUp: Bool) async throws {
    let old = table(days), without = table(days.filter { $0[0] != "2026-12-24" })
    var other = old.replacingOccurrences(of: change.0, with: change.1)
    if linesUp { other = try linedUp(other) }
    let expected = tableRows(without.replacingOccurrences(of: change.0, with: change.1))
    for merged in try await merges(old, without, other) {
        #expect(tableRows(merged).map { Array($0.prefix(3)) } == expected && merged.hasSuffix("\n\nafter"), "\(merged)")
    }
}

@MainActor @Test(arguments: 1...4, 1...4) func aRowDeletedWhileTheOtherDeviceAddsOne(_ deleted: Int, _ below: Int) async throws {
    var fewer = days, more = days
    fewer.remove(at: deleted)
    more.insert(["2026-12-31", "9", "new"], at: below + 1)
    let expected = more.filter { $0 != days[deleted] }
    for merged in try await merges(table(days), table(fewer), table(more)) {
        #expect(tableRows(merged) == expected && merged.hasSuffix("\n\nafter"), "\(merged)")
    }
}

/// Lines that were rewritten must not be merged letter by letter: both texts stay, to be tidied by hand.
@MainActor @Test(arguments: [
    ("- milk\n- eggs\n- bread", "- apples\n- pears\n- plums", "- soap\n- towels\n- paper"),
    ("We should meet on Tuesday to agree the budget.\nBring the latest figures with you",
     "Please bring your final figures to our meeting\nTuesday is when the money gets decided",
     "Let us settle spending plans early next week;\nhave all of the numbers ready by then"),
    // Every old letter is in the new line, in order.
    ("- tea\n- ham", "- take the car away\n- wash the dog", "- order more ink at noon\n- shop for a mat"),
])
func twoDevicesRewriteTheSameLines(_ old: String, _ one: String, _ two: String) async throws {
    for merged in try await merges(old, one, two) {
        for line in (one + "\n" + two).split(separator: "\n") {
            // Past the "- " that the list items keep.
            let text = line.hasPrefix("- ") ? line.dropFirst(2) : line
            #expect(merged.contains(text), "\(text): \(merged)")
        }
    }
}

private let priced = "| Item | Who | Price |\n| --- | --- | --- |\n| tea | Bo | 10 |\n| cake | Ana | 4 |"

/// What is taken out stays out, and the words beside it aren't typed again: a change the other
/// device makes to one of them would stand next to the old word, 10 and 12 reading as 102.
@MainActor @Test(arguments: [false, true])
func aColumnDeletedOnOneDeviceOrBoth(_ both: Bool) async throws {
    let at = NSRange(location: (priced as NSString).range(of: "Who").location, length: 0)
    let without = apply(priced, try #require(tableCommand(priced, selection: at, .deleteColumn)))
    let other = both ? without : priced.replacingOccurrences(of: " 10 ", with: " 12 ")
    let expected = both ? without : without.replacingOccurrences(of: " 10 ", with: " 12 ")
    #expect(try await merges(priced, without, other) == [expected])
}

@MainActor @Test(arguments: [
    // Both take the quote marks off.
    ("> 10 apples\n> 4 pears", "10 apples\n4 pears", "10 apples\n4 pears", "10 apples\n4 pears"),
    // A word goes while the next one changes.
    ("one big dog\ntwo big cats", "one dog\ntwo cats", "one big fox\ntwo big cows", "one fox\ntwo cows"),
    // A small change beside what goes, on the same line.
    ("the very long old 10 apples\nthe very long old 4 pears", "The 10 apples\nThe 4 pears",
     "the very long old 12 apples\nthe very long old 6 pears", "The 12 apples\nThe 6 pears"),
    // A line more in a list, and something at the end of the line above it.
    ("- milk\n- bread", "- milk\n- eggs\n- bread", "- milk, 2 l\n- bread", "- milk, 2 l\n- eggs\n- bread"),
    // A line less, and the same above it and below it.
    ("- milk\n- eggs\n- bread", "- milk\n- bread", "- milk, 2 l\n- eggs\n- rye bread", "- milk, 2 l\n- rye bread"),
    // No spaces around the cells.
    ("|item|who|price|\n|-|-|-|\n|tea|Ana|10|\n|cake|Ana|4|", "|item|who|price|\n|-|-|-|\n|tea|Eve|10|\n|cake|Eve|4|",
     "|item|who|price|\n|-|-|-|\n|tea|Ana|12|\n|cake|Ana|6|", "|item|who|price|\n|-|-|-|\n|tea|Eve|12|\n|cake|Eve|6|"),
])
func changesBesideEachOtherMergeCleanly(_ old: String, _ one: String, _ two: String, _ expected: String) async throws {
    #expect(try await merges(old, one, two) == [expected])
}

/// What another device writes at the end of a deleted line may not end up in the line above: 500 would read 5000.
@MainActor @Test(arguments: [
    ("- rent 500\n- food 105\n- fun 30", "- rent 500\n- fun 30", "- rent 500\n- food 1050\n- fun 30"),
    ("- [ ] call An\n- [ ] call Bo\n- [ ] eat", "- [ ] call An\n- [ ] eat", "- [ ] call An\n- [ ] call Bo at 5\n- [ ] eat"),
    ("rent 500\r\nfood 105\r\nfun 30", "rent 500\r\nfun 30", "rent 500\r\nfood 1050\r\nfun 30"),
])
func aDeletedLineLeavesTheLineAbove(_ old: String, _ one: String, _ two: String) async throws {
    for text in try await merges(old, one, two) { #expect(text.split(whereSeparator: \.isNewline).first == old.split(whereSeparator: \.isNewline).first, "\(text)") }
}

@MainActor @Test func anAgentEditsACellWhileColumnsLineUp() async throws {
    let dir = tempVault(); let lib = await openLibrary(dir)
    let b = Browser(library: lib)
    await b.createNote()
    let id = try #require(b.selectedNoteId)
    await b.edit(text: loose)
    let new = try linedUp(loose)
    // The agent's change is not shown yet when the line-up is saved, so it goes against the version from before.
    _ = try await agentCall(dir, agent: "Claude Code", tool: "update_note",
                            args: ["id": id, "body": loose.replacingOccurrences(of: "| Bo |", with: "| Cy |")])
    await b.edit(text: new)
    let merged = try await body(lib, id)
    for cell in cellTexts.dropLast() + ["Cy"] { #expect(count(cell, in: merged) == 1, "\(cell): \(merged)") }
    #expect(count("Bo", in: merged) == 0, "\(merged)")
}
