import Foundation
import Testing
@testable import WaymarkKit

func runs(_ t: String) -> [(String, MDStyle)] {
    markdownRuns(t).map { ((t as NSString).substring(with: $0.range), $0.style) }
}

@Test func headingTextAndFadedHashes() {
    let r = runs("## Sync\nbody")
    #expect(r.contains { $0 == ("##", .mark) })
    #expect(r.contains { $0 == ("Sync", .heading(2)) })
    #expect(!r.contains { $0.0 == "body" })
}

@Test func boldAfterEmojiLandsOnTheRightCharacters() {
    let r = runs("👋 **hi** there")
    #expect(r.contains { $0 == ("hi", .bold) })
    #expect(r.filter { $0.1 == .mark }.map(\.0) == ["**", "**"])
}

@Test func crlfLinesStyleTheSameAsLF() {
    #expect(runs("# A\r\n*b*").map(\.0) == runs("# A\n*b*").map(\.0))
}

@Test func nothingInsideACodeFenceIsInlineStyled() {
    let r = runs("```swift\nlet **x** = 1\n```\n**y**")
    #expect(r.contains { $0.1 == .codeBlock(language: "swift") })
    #expect(!r.contains { $0 == ("x", .bold) })
    #expect(r.contains { $0 == ("y", .bold) })
}

@Test func inlineCodeHidesEmphasis() {
    #expect(!runs("`**a**`").contains { $0.1 == .bold })
    #expect(runs("`**a**`").contains { $0 == ("**a**", .code) })
}

@Test func wikiLinkTitleAndBrackets() {
    let r = runs("see [[Sync protocol]].")
    #expect(r.contains { $0 == ("Sync protocol", .wikiLink(title: "Sync protocol")) })
    #expect(r.filter { $0.1 == .mark }.map(\.0) == ["[[", "]]"])
}

@Test func linkTextAndFadedUrl() {
    let r = runs("[site](https://a.b)")
    #expect(r.contains { $0 == ("site", .link(url: "https://a.b")) })
    #expect(r.contains { $0 == ("](https://a.b)", .mark) })
}

@Test func tasksAreCheckboxesAndDoneItemsAreMarked() {
    let r = runs("- [ ] todo\n- [x] shipped")
    #expect(r.contains { $0 == ("[ ]", .checkbox(checked: false)) })
    #expect(r.contains { $0 == ("[x]", .checkbox(checked: true)) })
    #expect(r.contains { $0 == ("shipped", .done) })
}

@Test func vaultImageReference() {
    let r = runs("![](wm-img://abc123)")
    #expect(r.contains { $0 == ("![](wm-img://abc123)", .image(hash: "abc123")) })
}

@Test func unclosedMarkersStyleNothing() {
    #expect(runs("**open and _also").isEmpty)
}

@Test func restyleIsOneParagraphUnlessAFenceMoves() {
    let old = "a\nb\nc", new = "a\nbx\nc"
    #expect(restyleRange(old: old, new: new, edited: NSRange(location: 3, length: 1)) == NSRange(location: 2, length: 3))
    let fenced = "a\n```\nc"
    #expect(restyleRange(old: "a\n``\nc", new: fenced, edited: NSRange(location: 4, length: 1)) == NSRange(location: 0, length: 7))
}

@Test func tenThousandWordsStyleQuickly() {
    let para = "## Heading\nSome **bold** and *italic* text with `code` and [[a link]] here.\n- [ ] task\n\n"
    let text = String(repeating: para, count: 700)
    let t0 = Date()
    _ = markdownRuns(text)
    #expect(Date().timeIntervalSince(t0) < 0.25)
}
