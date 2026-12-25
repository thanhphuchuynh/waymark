import XCTest

@MainActor
final class NavigationTests: XCTestCase {
    private var app: XCUIApplication!

    override func setUp() async throws {
        continueAfterFailure = false
        let vault = URL(filePath: NSTemporaryDirectory()).appending(path: UUID().uuidString)
        addTeardownBlock { try? FileManager.default.removeItem(at: vault) }
        app = XCUIApplication()
        app.launchArguments = ["--data-dir", vault.path, "-didStart", "YES"]
        app.launch()
        XCTAssertTrue(app.navigationBars["Waymark"].waitForExistence(timeout: 10))
    }

    /// From any list screen: a new note with this title (and body), then back to the list.
    private func newNote(_ title: String, body: String? = nil) {
        app.buttons["New Note"].firstMatch.tap()
        let field = app.textFields["title"]
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.tap()
        field.typeText(title)
        if let body {
            app.textViews["body"].tap()
            app.textViews["body"].typeText(body)
        }
        back()
    }

    private func back() { app.navigationBars.buttons.element(boundBy: 0).tap() }

    private func row(_ title: String) -> XCUIElement { app.staticTexts[title].firstMatch }

    func testNewNoteAppearsInInbox() {
        newNote("Groceries")
        XCTAssertTrue(app.navigationBars["Inbox"].waitForExistence(timeout: 5))
        XCTAssertTrue(row("Groceries").waitForExistence(timeout: 5))
    }

    func testReopenedNoteKeepsItsBody() {
        newNote("Milk", body: "milk")
        let body = app.textViews["body"]
        row("Milk").tap()
        XCTAssertTrue(body.waitForExistence(timeout: 5))
        XCTAssertEqual(body.value as? String, "milk")
        // Below the text: the caret goes to the end.
        body.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.9)).tap()
        body.typeText(" and eggs")
        back()
        row("Milk").tap()
        XCTAssertTrue(body.waitForExistence(timeout: 5))
        XCTAssertEqual(body.value as? String, "milk and eggs")
    }

    func testSwipeToTrashAndRestore() {
        newNote("Old")
        XCTAssertTrue(row("Old").waitForExistence(timeout: 5))
        app.cells.containing(.staticText, identifier: "Old").firstMatch.swipeLeft()
        app.buttons["Trash"].tap()
        XCTAssertTrue(row("Old").waitForNonExistence(timeout: 5))

        back()
        app.staticTexts["Trash"].tap()
        XCTAssertTrue(row("Old").waitForExistence(timeout: 5))
        app.cells.containing(.staticText, identifier: "Old").firstMatch.swipeLeft()
        app.buttons["Restore"].tap()
        XCTAssertTrue(row("Old").waitForNonExistence(timeout: 5))

        back()
        app.staticTexts["Inbox"].tap()
        XCTAssertTrue(row("Old").waitForExistence(timeout: 5))
    }

    func testSearchFindsBody() {
        newNote("Shopping", body: "milk")
        newNote("Other", body: "eggs")
        back()
        let search = app.searchFields.firstMatch
        XCTAssertTrue(search.waitForExistence(timeout: 5))
        search.tap()
        search.typeText("milk")
        XCTAssertTrue(row("Shopping").waitForExistence(timeout: 5))
        XCTAssertTrue(row("Other").waitForNonExistence(timeout: 5))
        XCTAssertEqual(app.cells.count, 1)
    }

    func testEmptyNotebookShowsEmptyState() {
        app.navigationBars.buttons["New Notebook"].tap()   // the toolbar's, not Personal's
        let name = app.alerts.textFields.firstMatch
        XCTAssertTrue(name.waitForExistence(timeout: 5))
        name.typeText("Work")
        app.alerts.buttons["Create"].tap()
        XCTAssertTrue(app.staticTexts["Work"].waitForExistence(timeout: 5))
        app.staticTexts["Work"].tap()
        XCTAssertTrue(app.staticTexts["No notes in Work"].waitForExistence(timeout: 5))
    }
}
