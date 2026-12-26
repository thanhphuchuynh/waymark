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

@Test func aSplitParagraphIsRestyledOnBothSides() {
    // ↩ in a heading: the rest of it is a line of its own.
    let new = "a\n# He\nading\nb"
    #expect(restyleRange(old: "a\n# Heading\nb", new: new, edited: NSRange(location: 6, length: 1)) == NSRange(location: 2, length: 11))
    // Behind the last line, and at a line's end, there is nothing more.
    #expect(restyleRange(old: "a", new: "a\n", edited: NSRange(location: 1, length: 1)) == NSRange(location: 0, length: 2))
    #expect(restyleRange(old: "a\nb", new: "ax\nb", edited: NSRange(location: 1, length: 1)) == NSRange(location: 0, length: 3))
}

@Test func manyRangesAreTheWholeNoteOnce() {
    func r(_ from: Int, _ length: Int) -> NSRange { NSRange(location: from, length: length) }
    #expect(restyleRanges([r(10, 5), r(0, 3), r(12, 6), r(3, 2), r(40, 0)], length: 100) == [r(0, 5), r(10, 8)])
    #expect(restyleRanges([r(90, 50)], length: 100) == [r(90, 10)])
    #expect(restyleRanges((0..<20).map { r($0 * 4, 2) }, length: 100).count == 20)
    #expect(restyleRanges((0..<21).map { r($0 * 4, 2) }, length: 100) == [r(0, 100)])
    #expect(restyleRanges([], length: 0) == [])
}

@Test func tenThousandWordsStyleQuickly() {
    let para = "## Heading\nSome **bold** and *italic* text with `code` and [[a link]] here.\n- [ ] task\n\n"
    let text = String(repeating: para, count: 700)
    let t0 = Date()
    _ = markdownRuns(text)
    #expect(Date().timeIntervalSince(t0) < 0.25)
}

@Test func checkboxesWikiLinksAndLinksAreClickable() {
    let t = "- [ ] a [[Sync protocol]] [x](https://a.b)"
    let urls = markdownRuns(t).compactMap { linkURL(for: $0)?.absoluteString }
    #expect(urls == ["waymark-check:2", "waymark-note:Sync%20protocol", "https://a.b"])
}

@Test func stylingOneParagraphOfALongNoteIsQuickAndTheSame() {
    let para = "## Heading\nSome **bold** and *italic* text with `code` and [[a link]] here.\n- [ ] task\n\n"
    let text = "```\nfenced **not bold**\n```\n" + String(repeating: para, count: 700)
    let r = (text as NSString).paragraphRange(for: NSRange(location: (text as NSString).length / 2, length: 0))
    let t0 = Date()
    let part = markdownRuns(text, in: r)
    #expect(Date().timeIntervalSince(t0) < 0.01)
    #expect(part == markdownRuns(text).filter { NSIntersectionRange($0.range, r).length > 0 })
    #expect(markdownRuns(text, in: NSRange(location: 5, length: 3)).contains { $0.style == .codeBlock(language: nil) })
}

@Test func audioReferenceIsOneRun() {
    let hash = String(repeating: "a1", count: 32)
    let audio = "![Talk](wm-audio://\(hash))", image = "![](wm-img://\(hash))"
    let r = runs(audio + "\n" + image)
    #expect(r.map(\.0) == [audio, image])
    #expect(r.map(\.1) == [.audio(hash: hash, name: "Talk"), .image(hash: hash)])
}

@Test func formulaMarksFade() {
    let r = runs("so $a_1 + b_2$ *here*")
    #expect(r.map(\.0) == ["$", "a_1 + b_2", "$", "*", "here", "*"])
    #expect(r.map(\.1) == [.mark, .math(tex: "a_1 + b_2"), .mark, .mark, .italic, .mark])
}

@Test func formulasSitInsideEmphasisAndLinksButDoNotCrossTheirMarks() {
    #expect(runs("**$x$**").contains { $0 == ("$x$", .bold) })
    #expect(runs("[$n$](u)").contains { $0 == ("$n$", .link(url: "u")) })
    #expect(!runs("$[a](u)$").contains { $0.1 == .link(url: "u") })
    #expect(!runs("[q](https://a.b/?$f=x&$top=5)").contains { if case .math = $0.1 { true } else { false } })
}

@Test func inlineRunsStayInsideTheRange() {
    let t = "| $a | b$ **c** |"
    let cell = (t as NSString).range(of: "b$ **c**")
    #expect(inlineRuns(t, in: cell).map(\.style) == [.mark, .bold, .mark])
}

@Test func dollarNamesKeepTheirBoldAndLinks() {
    #expect(runs("**$HOME** and **$PATH**").filter { $0.1 == .bold }.map(\.0) == ["$HOME", "$PATH"])
    #expect(runs("[$HOME](a) [$PATH](b)").contains { $0 == ("$PATH", .link(url: "b")) })
    #expect(runs("[[$ref]] [[$id]]").contains { $0 == ("$id", .wikiLink(title: "$id")) })
}

@Test func backticksLaterOnTheLineMakeNoFence() {
    let r = runs("```npm i``` installs it\n**y**")
    #expect(!r.contains { if case .codeBlock = $0.1 { true } else { false } })
    #expect(r.contains { $0 == ("y", .bold) })
    #expect(runs("~~~ a`b\n**y**").contains { $0.1 == .codeBlock(language: "a") })   // tildes may
}

@Test func aClosingFenceHasNothingAfterIt() {
    let r = runs("```\n```js\n**x**\n```  \n**y**")
    #expect(!r.contains { $0 == ("x", .bold) })
    #expect(r.contains { $0 == ("y", .bold) })
}
