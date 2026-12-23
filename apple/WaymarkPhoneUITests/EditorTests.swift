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
}
