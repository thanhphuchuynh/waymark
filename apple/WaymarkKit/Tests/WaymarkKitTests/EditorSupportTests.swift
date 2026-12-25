import Foundation
import Testing
@testable import WaymarkKit

@MainActor @Test func pastedImageBecomesAReferenceAndReadsBack() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    await b.createNote()
    // A 1×1 PNG.
    let png = try #require(Data(base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhWpRNQAAAABJRU5ErkJggg=="))
    let ref = try await b.addImage(png)
    #expect(ref.hasPrefix("![](wm-img://") && ref.hasSuffix(")"))
    let hash = String(ref.dropFirst("![](wm-img://".count).dropLast())
    #expect(await lib.image(hash) == png)
}

@MainActor @Test func wikiLinkOpensTheNoteByTitle() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    await b.createNote(); let first = try #require(b.selectedNoteId)
    await b.setTitle("Sync protocol")
    await b.createNote()
    #expect(await b.openNote(titled: "sync PROTOCOL"))
    #expect(b.selectedNoteId == first)
    #expect(await b.openNote(titled: "nope") == false)
    #expect(lib.noteTitles.contains("Sync protocol"))
}

@Test func fittedImageSizeKeepsAspectAndCaps() {
    #expect(fittedImageSize(CGSize(width: 1000, height: 500), width: 300) == CGSize(width: 300, height: 150))
    #expect(fittedImageSize(CGSize(width: 100, height: 1000), width: 300) == CGSize(width: 48, height: 480))
    #expect(fittedImageSize(CGSize(width: 0, height: 10), width: 300) == .zero)
}

@Test func defaultVaultFolderForThisPlatform() {
    #if os(iOS)
    #expect(defaultDataDir().hasSuffix("/Library/Application Support/Waymark/vault"))
    #else
    #expect(defaultDataDir().hasSuffix("/Library/Application Support/app.waymark.desktop/vault"))
    #endif
}

@MainActor @Test func opensWithSessionOptions() async {
    let lib = Library(defaults: UserDefaults(suiteName: "waymark-test-\(UUID().uuidString)")!)
    await lib.open(dataDir: tempVault(), keychain: false,
                   options: SessionOptions(agentEndpoint: false, autoSync: false, deviceName: "Test phone"))
    #expect(lib.phase == .firstLaunch)
}

/// The iPhone saves a new device name before signing in: the vault opens again to use it.
@MainActor @Test func reopensWithNewOptions() async throws {
    let lib = Library(defaults: UserDefaults(suiteName: "waymark-test-\(UUID().uuidString)")!)
    await lib.open(dataDir: tempVault(), keychain: false,
                   options: SessionOptions(agentEndpoint: false, autoSync: false, deviceName: "iPhone"))
    let b = Browser(library: lib)
    await b.createNote()
    try await lib.reopen(options: SessionOptions(agentEndpoint: false, autoSync: false, deviceName: "Ana's phone"))
    #expect(lib.phase == .ready)
    #expect(lib.count(.allNotes) == 1)
    _ = try await lib.run { try $0.listNotes(filter: NoteFilter(notebookId: nil, tag: nil, status: nil, trashed: false)) }
}

private func applied(_ edits: [TextEdit], to old: String) -> String {
    let s = NSMutableString(string: old)
    for e in edits.reversed() { s.replaceCharacters(in: NSRange(location: Int(e.from), length: Int(e.to - e.from)), with: e.insert) }
    return s as String
}

/// The text each edit takes out, and the text it puts in.
private func touched(_ edits: [TextEdit], of old: String) -> [String] {
    edits.flatMap { [(old as NSString).substring(with: NSRange(location: Int($0.from), length: Int($0.to - $0.from))), $0.insert] }
}

private struct SeededPairs: RandomNumberGenerator {
    var state: UInt64
    mutating func next() -> UInt64 {   // SplitMix64
        state &+= 0x9E3779B97F4A7C15
        var z = state
        z = (z ^ (z >> 30)) &* 0xBF58476D1CE4E5B9
        z = (z ^ (z >> 27)) &* 0x94D049BB133111EB
        return z ^ (z >> 31)
    }
}

@Test func smallEditsRebuildTheText() {
    let rows = (0..<50).map { "| r\($0) | x |" }
    var cases = [
        ("", "a"), ("note", "notes"), ("a\nb", "a\npasted\nlines\nb"), ("one\ntwo\nthree", "one\nthree"),
        (rows.joined(separator: "\n"), rows.map { $0 + " new |" }.joined(separator: "\n")),
        ("a 😀 b\nc", "a 😃 b\nc"), ("x\r\ny\r\nz", "x1\r\ny\r\nz2"), ("é\nb", "e\u{301}\nb!"),
    ]
    var random = SeededPairs(state: 4)
    let pieces = ["a", "b", " ", "-", "|", "\n", "\n", "\r\n", "é", "\u{301}", "😀", "😃", "🇻", "🇳", "👨", "\u{200D}"]
    func text() -> String { (0..<Int.random(in: 0...30, using: &random)).map { _ in pieces.randomElement(using: &random)! }.joined() }
    for _ in 0..<200 { cases.append((text(), text())) }
    for (old, new) in cases {
        let edits = smallEdits(from: old, to: new)
        #expect(Array(applied(edits, to: old).utf16) == Array(new.utf16), "\(old.debugDescription) -> \(new.debugDescription)")
        #expect(zip(edits, edits.dropFirst()).allSatisfy { $0.to <= $1.from })
    }
    #expect(smallEdits(from: "same\ntext", to: "same\ntext").isEmpty)
    // The new column is one edit a row.
    #expect(smallEdits(from: cases[4].0, to: cases[4].1).count == 50)
}

@Test func smallEditsKeepCharactersWhole() {
    // Half a character merged on another device would leave a broken one.
    let cases = [
        ("cafe", "cafe\u{301}", "e", "e\u{301}"),
        ("a 🇻🇳 b", "a 🇻🇺 b", "🇻🇳", "🇻🇺"),
        ("👨‍👩‍👧", "👨‍👩‍👦", "👨‍👩‍👧", "👨‍👩‍👦"),
        // A rewritten line goes by whole words.
        ("x\ncafe\ny", "x1\ncafe\u{301}\ny", "cafe", "cafe\u{301}"),
        ("🇻🇳\nb", "🇻🇺\nb!", "🇻🇳", "🇻🇺"),
    ]
    for (old, new, out, into) in cases {
        let parts = touched(smallEdits(from: old, to: new), of: old).map { Array($0.utf16) }
        #expect(parts.contains(Array(out.utf16)) && parts.contains(Array(into.utf16)), "\(old) -> \(new): \(parts)")
    }
}

@Test func typingStaysOneEdit() {
    let note = "# Title\n\nsome text here\n| a | b |\n"
    for new in [note.replacingOccurrences(of: "text", with: "texts"), note.replacingOccurrences(of: "some ", with: ""),
                note.replacingOccurrences(of: "| b |", with: "| bee |"), note + "x"] {
        #expect(smallEdits(from: note, to: new) == [singleEdit(from: note, to: new)!])
    }
}

@Test func lineUpSendsOnlySpacesAndDashes() throws {
    // The second table's columns change their alignment, so the padding moves to the other side of the text.
    for text in ["| name | n |\n|---|--:|\n| a longer cell | 1 |\n| b | 22222 |",
                 "| Description | n |\n| ----------: | - |\n| ab          | 1 |\n| c d         | 2 |"] {
        let c = try #require(lineUp(text, tableAt: 0, keeping: NSRange(location: 0, length: 0)))
        let new = apply(text, c)
        let edits = smallEdits(from: text, to: new)
        #expect(Array(applied(edits, to: text).utf16) == Array(new.utf16))
        #expect(touched(edits, of: text).joined().allSatisfy { $0 == " " || $0 == "-" }, "\(edits)")
    }
}

@Test func linesWithNothingInCommonAreOneEditEach() {
    // Comparing them would take seconds, on the main actor.
    var random = SeededPairs(state: 9)
    for (lines, width) in [(400, 400), (20, 2000)] {
        func text() -> String {
            (0..<lines).map { _ in String((0..<width).map { _ in "abcdefghij".randomElement(using: &random)! }) }.joined(separator: "\n")
        }
        #expect(smallEdits(from: text(), to: text()).count == lines, "\(lines) x \(width)")
    }
}

@Test func wideTablesStaySmallEdits() throws {
    let cell = String(repeating: "word ", count: 12)
    let rows = (0..<200).map { "r\($0) \(cell)| \($0 % 7 == 0 ? cell : "x") | \(cell)z" }
    // Without the outer pipes lining up writes them, which changes more than the padding.
    for body in [rows, rows.map { "| \($0) |" }] {
        let text = (["a | b | c", "--|---|--"] + body).joined(separator: "\n")
        let new = apply(text, try #require(lineUp(text, tableAt: 0, keeping: NSRange(location: 0, length: 0))))
        let edits = smallEdits(from: text, to: new)
        #expect(edits.count > 200)
        #expect(Array(applied(edits, to: text).utf16) == Array(new.utf16))
        #expect(touched(edits, of: text).joined().allSatisfy { " -|".contains($0) })
        // A column in the middle of every row.
        let wider = new.split(separator: "\n").map { $0.replacingOccurrences(of: "z", with: "z | new") }.joined(separator: "\n")
        let added = smallEdits(from: new, to: wider)
        #expect(added.count == 200)
        #expect(Array(applied(added, to: new).utf16) == Array(wider.utf16))
    }
}

@Test func oneVeryLongCellLeavesSmallEdits() throws {
    // Lining up pads every row to it.
    let text = "| a | b |\n|---|---|\n| \(String(repeating: "long ", count: 420)) | x |\n| short | y |\n| other | z |"
    let new = apply(text, try #require(lineUp(text, tableAt: 0, keeping: NSRange(location: 0, length: 0))))
    let edits = smallEdits(from: text, to: new)
    #expect(Array(applied(edits, to: text).utf16) == Array(new.utf16))
    #expect(edits.count > 4)
    #expect(touched(edits, of: text).joined().allSatisfy { " -".contains($0) })
}
