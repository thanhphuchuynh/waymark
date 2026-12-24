import XCTest

@MainActor
final class FirstLaunchTests: XCTestCase {
    private var vault: URL!

    override func setUp() async throws {
        continueAfterFailure = false
        vault = URL(filePath: NSTemporaryDirectory()).appending(path: UUID().uuidString)
        let dir = vault!
        addTeardownBlock { try? FileManager.default.removeItem(at: dir) }
    }

    /// `-didStart NO` overrides whatever an earlier test left in the app's defaults.
    private func launch(firstTime: Bool = true) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--data-dir", vault.path] + (firstTime ? ["-didStart", "NO"] : [])
        app.launch()
        return app
    }

    func testFirstLaunchStartWriting() {
        let app = launch()
        XCTAssertTrue(app.buttons["Start writing"].waitForExistence(timeout: 10))
        XCTAssertTrue(app.buttons["Join a synced vault"].exists)
        app.buttons["Start writing"].tap()
        XCTAssertTrue(app.navigationBars["Waymark"].waitForExistence(timeout: 5))
    }

    func testJoinNeedsTwelveCharacterPassword() {
        let app = launch()
        XCTAssertTrue(app.buttons["Join a synced vault"].waitForExistence(timeout: 10))
        app.buttons["Join a synced vault"].tap()
        XCTAssertEqual(app.textFields["Device name"].value as? String, "iPhone")
        // Typed but never sent: Sign In stays off, so nothing reaches the network.
        type("https://notes.example.com", into: app.textFields["https://notes.example.com"]) // the field shows its prompt
        type("ana", into: app.textFields["Username"])
        type("short", into: app.secureTextFields["Password"])
        app.buttons["First sign-in on a new account?"].tap()
        type("ABCD-1234", into: app.textFields["Setup code"])
        type("short", into: app.secureTextFields["Confirm password"])
        XCTAssertTrue(app.staticTexts["The password you enter becomes the account’s password: use at least 12 characters."].exists)
        XCTAssertFalse(app.buttons["Sign In"].isEnabled)
    }

    func testSecondLaunchSkipsFirstLaunch() {
        let app = launch()
        XCTAssertTrue(app.buttons["Start writing"].waitForExistence(timeout: 10))
        app.buttons["Start writing"].tap()
        XCTAssertTrue(app.navigationBars["Waymark"].waitForExistence(timeout: 5))
        app.terminate()

        let again = launch(firstTime: false)
        XCTAssertTrue(again.navigationBars["Waymark"].waitForExistence(timeout: 10))
        XCTAssertFalse(again.buttons["Start writing"].exists)
    }

    private func type(_ text: String, into field: XCUIElement) {
        field.tap()
        field.typeText(text)
    }
}
