import XCTest

@MainActor
final class EditorTests: XCTestCase {
    private var app: XCUIApplication!
    private var vault: URL!

    override func setUp() async throws {
        continueAfterFailure = false
        vault = URL(filePath: NSTemporaryDirectory()).appending(path: UUID().uuidString)
        let dir = vault!
        addTeardownBlock { try? FileManager.default.removeItem(at: dir) }
        launch()
    }

    private func launch() {
        app = XCUIApplication()
        app.launchArguments = ["--data-dir", vault.path, "-didStart", "YES"]
        app.launch()
        XCTAssertTrue(app.navigationBars["Waymark"].waitForExistence(timeout: 10))
    }

    private var body: XCUIElement { app.textViews["body"] }

    private func newNote(_ title: String, body text: String? = nil) {
        app.buttons["New Note"].firstMatch.tap()
        let field = app.textFields["title"]
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.tap()
        field.typeText(title)
        if let text {
            body.tap()
            body.typeText(text)
        }
    }

    private func back() { app.navigationBars.buttons.element(boundBy: 0).tap() }

    func testTypedMarkdownIsSavedVerbatim() {
        let typed = "# Title\n**bold** and [ ] task"
        newNote("Styled", body: typed)
        XCTAssertEqual(body.value as? String, typed)
        back()   // leaving the note saves it
        XCTAssertTrue(app.staticTexts["Styled"].waitForExistence(timeout: 5))

        app.terminate()
        launch()
        app.staticTexts["Inbox"].tap()
        app.staticTexts["Styled"].firstMatch.tap()
        XCTAssertTrue(body.waitForExistence(timeout: 5))
        XCTAssertEqual(body.value as? String, typed)
    }

    /// Mid-typing to the Home Screen, then iOS ends the app at once: the text is still there.
    /// (The 500 ms autosave may also have written it: `backgroundSaveWritesQueuedTyping` is the exact check.)
    func testTypingSurvivesGoingToTheBackground() {
        newNote("Away", body: "last words")
        XCUIDevice.shared.press(.home)
        XCTAssertTrue(app.wait(for: .runningBackground, timeout: 5) || app.state == .runningBackgroundSuspended)
        app.terminate()
        launch()
        app.staticTexts["Inbox"].tap()
        app.staticTexts["Away"].firstMatch.tap()
        XCTAssertTrue(body.waitForExistence(timeout: 5))
        XCTAssertEqual(body.value as? String, "last words")
    }

    func testWikiLinkOpensNote() {
        newNote("B")
        back()
        newNote("A", body: "[[B]]")
        let link = body.links.firstMatch
        XCTAssertTrue(link.waitForExistence(timeout: 5))
        link.tap()
        let title = app.textFields["title"]
        let opened = XCTNSPredicateExpectation(predicate: NSPredicate(format: "value == 'B'"), object: title)
        XCTAssertEqual(XCTWaiter().wait(for: [opened], timeout: 5), .completed)
    }

    func testBoldButtonWrapsSelection() {
        newNote("Bold", body: "hello")
        // Double-tap the word (the text starts inside a 20 pt left, 8 pt top inset).
        body.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: 34, dy: 22)).doubleTap()
        app.buttons["Bold"].tap()
        XCTAssertEqual(body.value as? String, "**hello**")
    }

    func testTapCheckboxTicksOnlyThatTask() {
        newNote("Tasks", body: "- [ ] a\n- [ ] b")
        let box = body.links.element(boundBy: 1)
        XCTAssertTrue(box.waitForExistence(timeout: 5))
        box.tap()
        let ticked = XCTNSPredicateExpectation(predicate: NSPredicate(format: "value == %@", "- [ ] a\n- [x] b"), object: body)
        XCTAssertEqual(XCTWaiter().wait(for: [ticked], timeout: 5), .completed)
        // Still editing, caret where it was: the next keystroke lands at the end.
        XCTAssertTrue(app.buttons["Hide Keyboard"].exists)
        body.typeText("!")
        XCTAssertEqual(body.value as? String, "- [ ] a\n- [x] b!")
    }

    func testLinkSuggestionCompletesTitle() {
        newNote("Sync protocol")
        back()
        newNote("A", body: "see [[syn")
        let suggestion = app.buttons["Sync protocol"]
        XCTAssertTrue(suggestion.waitForExistence(timeout: 5))
        suggestion.tap()
        XCTAssertEqual(body.value as? String, "see [[Sync protocol]]")
    }

    /// The suggestion row makes the keyboard's bar taller: the line being typed stays above it.
    func testSuggestionsDoNotCoverTheTypedLine() {
        newNote("Sync protocol")
        back()
        // Enough lines that the last one sits at the bottom. Its wiki link gives the line a frame.
        newNote("A", body: String(repeating: "line\n", count: 25) + "[[Sync protocol]] [[syn")
        let suggestion = app.buttons["Sync protocol"]
        XCTAssertTrue(suggestion.waitForExistence(timeout: 5))
        let line = body.links.firstMatch
        XCTAssertTrue(line.waitForExistence(timeout: 5))
        let above = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in
            MainActor.assumeIsolated { line.frame.maxY <= suggestion.frame.minY }
        }, object: nil)
        XCTAssertEqual(XCTWaiter().wait(for: [above], timeout: 5), .completed,
                       "line \(line.frame) is under the suggestions \(suggestion.frame)")
    }
}
