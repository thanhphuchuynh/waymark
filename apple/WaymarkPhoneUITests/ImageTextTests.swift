import UIKit
import WaymarkKit
import XCTest

private final class Silent: SessionListener {
    func noteChanged(id: String, source: ChangeSource) {}
    func notesChanged() {}
    func syncStatusChanged(status: SyncState) {}
}

@MainActor
final class ImageTextTests: XCTestCase {
    /// A note "Receipt" holding a drawn image whose text is already stored.
    private func seed(_ vault: URL) async throws {
        let store = try VaultStore(dataDir: vault, keychain: false, listener: Silent())
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let png = UIGraphicsImageRenderer(size: CGSize(width: 600, height: 300), format: format).pngData { c in
            UIColor.white.setFill()
            c.fill(CGRect(x: 0, y: 0, width: 600, height: 300))
            ("Zebrafish 42" as NSString).draw(at: CGPoint(x: 60, y: 110),
                                              withAttributes: [.font: UIFont.boldSystemFont(ofSize: 64),
                                                               .foregroundColor: UIColor.black])
        }
        try await store.run { s in
            let hash = try s.addMedia(bytes: png).hash
            let id = try s.createNote(notebookId: nil).id
            _ = try s.setTitle(id: id, title: "Receipt")
            _ = try s.applyEdit(id: id, edits: [TextEdit(from: 0, to: 0, insert: "top\n![](wm-img://\(hash))\nbottom")],
                                baseVersion: nil)
            try s.setMediaText(noteId: id, hash: hash, text: .image(lines: [TextLine(text: "Zebrafish 42", x: 0.1, y: 0.35, w: 0.6, h: 0.25)]))
            _ = s.saveNow()
        }
        store.shutdown()
    }

    private func launch() async throws -> XCUIApplication {
        continueAfterFailure = false
        let vault = URL(filePath: NSTemporaryDirectory()).appending(path: UUID().uuidString)
        addTeardownBlock { try? FileManager.default.removeItem(at: vault) }
        try await seed(vault)
        let app = XCUIApplication()
        app.launchArguments = ["--data-dir", vault.path, "-didStart", "YES"]
        app.launch()
        app.staticTexts["Inbox"].tap()
        return app
    }

    private func attach(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    func testTapImageOpensViewerWithText() async throws {
        let app = try await launch()
        app.staticTexts["Receipt"].firstMatch.tap()
        let image = app.buttons["noteImage"].firstMatch
        XCTAssertTrue(image.waitForExistence(timeout: 10))
        XCTAssertEqual(app.buttons.matching(identifier: "noteImage").count, 1)
        attach(app, "note")

        // With the keyboard up: opening the image puts it away, so nothing can type at the caret.
        let body = app.textViews["body"]
        body.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.05)).tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
        let before = body.value as? String
        image.tap()

        XCTAssertTrue(app.staticTexts["Text in this image"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["Zebrafish 42"].exists)
        XCTAssertFalse(app.keyboards.firstMatch.exists)
        XCTAssertGreaterThanOrEqual(app.buttons["Copy Text"].frame.height, 44)
        XCTAssertGreaterThanOrEqual(app.buttons["Close"].frame.height, 44)
        XCTAssertGreaterThanOrEqual(app.buttons["Close"].frame.width, 44)
        attach(app, "viewer")

        app.buttons["Close"].tap()
        XCTAssertTrue(image.waitForExistence(timeout: 5))
        XCTAssertFalse(app.keyboards.firstMatch.exists)
        XCTAssertEqual(body.value as? String, before)

        // Off the text too.
        body.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.05)).tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
        image.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.9)).tap()
        XCTAssertTrue(app.staticTexts["Text in this image"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.keyboards.firstMatch.exists)
    }

    func testLongPressOffersCopyAndOpen() async throws {
        let app = try await launch()
        app.staticTexts["Receipt"].firstMatch.tap()
        let image = app.buttons["noteImage"].firstMatch
        XCTAssertTrue(image.waitForExistence(timeout: 10))
        // Below the drawn text: on it, a long press is Live Text's (where the device has it).
        // With the keyboard up, as when writing: the menu opens and the note is left alone.
        app.textViews["body"].coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.05)).tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
        image.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.9)).press(forDuration: 1.2)
        XCTAssertTrue(app.buttons["Copy All Text"].waitForExistence(timeout: 5))
        attach(app, "menu")
        app.buttons["Open Image"].tap()
        XCTAssertTrue(app.staticTexts["Zebrafish 42"].waitForExistence(timeout: 5))
    }

    /// Selecting a word in the picture is Live Text's, and puts the keyboard away.
    func testLongPressOnTextSelectsWithLiveText() async throws {
        let app = try await launch()
        app.staticTexts["Receipt"].firstMatch.tap()
        let image = app.buttons["noteImage"].firstMatch
        XCTAssertTrue(image.waitForExistence(timeout: 10))
        let body = app.textViews["body"]
        body.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.05)).tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
        let before = body.value as? String
        sleep(3)   // the analysis
        image.coordinate(withNormalizedOffset: CGVector(dx: 0.3, dy: 0.5)).press(forDuration: 1.2)
        XCTAssertTrue(app.menuItems["Copy"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.buttons["Copy All Text"].exists)
        XCTAssertFalse(app.keyboards.firstMatch.exists)
        XCTAssertEqual(body.value as? String, before)
        // The formatting bar rides on the editor's focus: gone means keys can't reach the note.
        XCTAssertTrue(app.buttons["Hide Keyboard"].waitForNonExistence(timeout: 5))
        attach(app, "live text")

        // With no keyboard up too, holding a word selects it and doesn't open the viewer.
        app.terminate()
        app.launch()
        app.staticTexts["Inbox"].tap()
        app.staticTexts["Receipt"].firstMatch.tap()
        XCTAssertTrue(image.waitForExistence(timeout: 10))
        sleep(3)
        image.coordinate(withNormalizedOffset: CGVector(dx: 0.3, dy: 0.5)).press(forDuration: 1.2)
        XCTAssertTrue(app.menuItems["Copy"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.staticTexts["Text in this image"].waitForExistence(timeout: 2))
    }

    func testOverlayGoesWithTheReference() async throws {
        let app = try await launch()
        app.staticTexts["Receipt"].firstMatch.tap()
        let image = app.buttons["noteImage"].firstMatch
        XCTAssertTrue(image.waitForExistence(timeout: 10))
        let body = app.textViews["body"]
        body.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.05)).tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
        body.typeKey("a", modifierFlags: .command)
        body.typeText("gone")
        XCTAssertTrue(image.waitForNonExistence(timeout: 5))
    }

    func testSearchShowsFoundInImage() async throws {
        let app = try await launch()
        XCTAssertTrue(app.staticTexts["Receipt"].waitForExistence(timeout: 5))
        app.swipeDown()   // the search field hides above the list
        let search = app.searchFields.firstMatch
        XCTAssertTrue(search.waitForExistence(timeout: 5))
        search.tap()
        search.typeText("zebrafish")
        XCTAssertTrue(app.staticTexts["Found in image"].waitForExistence(timeout: 5))
        attach(app, "search")
    }
}
