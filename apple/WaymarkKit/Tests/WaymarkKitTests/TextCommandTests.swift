import Foundation
import Testing
@testable import WaymarkKit

func apply(_ t: String, _ c: TextCommand?) -> String {
    guard let c else { return t }
    return (t as NSString).replacingCharacters(in: NSRange(location: Int(c.edit.from), length: Int(c.edit.to - c.edit.from)), with: c.edit.insert)
}

@Test func tabNestsAListItemAndShiftTabUndoesIt() {
    let t = "- a\n- b"
    let nested = apply(t, indentList(t, selection: NSRange(location: 5, length: 0), outdent: false))
    #expect(nested == "- a\n  - b")
    #expect(apply(nested, indentList(nested, selection: NSRange(location: 7, length: 0), outdent: true)) == t)
}

@Test func tabOutsideAListIsNotOurs() {
    #expect(indentList("plain", selection: NSRange(location: 2, length: 0), outdent: false) == nil)
}

@Test func clickingACheckboxTicksIt() {
    let t = "👋\n- [ ] ship"
    let at = (t as NSString).range(of: "[ ]").location + 1
    #expect(apply(t, toggleCheckbox(t, at: at)) == "👋\n- [x] ship")
}

@Test func boldWrapsAndUnwraps() {
    let t = "say hi"
    let c = wrap(t, selection: NSRange(location: 4, length: 2), marker: "**")
    #expect(apply(t, c) == "say **hi**")
    #expect(c.selection == NSRange(location: 6, length: 2))
    let back = apply(t, c)
    #expect(apply(back, wrap(back, selection: c.selection, marker: "**")) == t)
}

@Test func headingSetsReplacesAndClears() {
    let t = "## Title"
    #expect(apply(t, setHeading(t, selection: NSRange(location: 4, length: 0), level: 1)) == "# Title")
    #expect(apply(t, setHeading(t, selection: NSRange(location: 4, length: 0), level: 2)) == "Title")
}

@Test func linkSelectsThePlaceholderUrl() {
    let t = "docs"
    let c = makeLink(t, selection: NSRange(location: 0, length: 4))
    #expect(apply(t, c) == "[docs](url)")
    #expect((apply(t, c) as NSString).substring(with: c.selection) == "url")
}

@Test func taskToggle() {
    #expect(apply("buy", toggleTask("buy", selection: NSRange(location: 1, length: 0))) == "- [ ] buy")
    #expect(apply("- [ ] buy", toggleTask("- [ ] buy", selection: NSRange(location: 7, length: 0))) == "buy")
}

@Test func wikiPrefixOnlyInsideAnOpenLink() {
    let t = "see [[Sync pro"
    #expect(wikiPrefix(t, cursor: 14).map { (t as NSString).substring(with: $0) } == "Sync pro")
    #expect(wikiPrefix("see [[done]] x", cursor: 14) == nil)
    #expect(wikiPrefix("[[a\nb", cursor: 5) == nil)
}

@Test func listToggle() {
    #expect(apply("buy", toggleList("buy", selection: NSRange(location: 1, length: 0))) == "- buy")
    #expect(apply("  - buy", toggleList("  - buy", selection: NSRange(location: 5, length: 0))) == "  buy")
    #expect(apply("- [x] buy", toggleList("- [x] buy", selection: NSRange(location: 7, length: 0))) == "- buy")
    let c = toggleList("a\nbuy", selection: NSRange(location: 3, length: 0))
    #expect(c.selection == NSRange(location: 5, length: 0))
}
